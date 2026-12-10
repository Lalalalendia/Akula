use super::agent_principals::{AgentCredentialStore, AuthenticatedAgent};
use super::http::{refused, Connection, Failure, Head, Response};
use super::protocol;
use serde_json::Value;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
mod browser_guard;
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 16;
const MAX_PARALLEL_READS: usize = 4;
// Bound how long the accept loop waits for a reclaimed *idle* connection.
const RECLAIM_WAIT: Duration = Duration::from_millis(500);

pub type SharedToolCaller = Arc<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>;

pub struct RunningServer {
    address: SocketAddr,
    endpoint: Arc<Endpoint>,
    accepting: JoinHandle<()>,
}

/// Never treat host-issued agent credentials as the legacy full-access bearer.
/// ScopedDenyAll is an opt-in bootstrap until per-vault grants exist.
enum AuthenticationMode {
    Legacy(String),
    ScopedDenyAll(Arc<Mutex<AgentCredentialStore>>),
}

/// Host-owned identity, never created from MCP clientInfo or tool arguments.
/// No Agent variant has data capabilities at this bootstrap stage.
enum RequestPrincipal {
    Legacy,
    Agent(AuthenticatedAgent),
}

impl AuthenticationMode {
    fn authenticate(&self, head: &Head) -> Option<RequestPrincipal> {
        match self {
            Self::Legacy(token) => authorized(head, token).then_some(RequestPrincipal::Legacy),
            Self::ScopedDenyAll(store) => {
                if head.header_count("authorization") != 1 {
                    return None;
                }
                let (scheme, credential) = head.header("authorization")?
                    .trim().split_once(' ')?;
                if !scheme.eq_ignore_ascii_case("bearer") || credential.trim().is_empty() {
                    return None;
                }
                let store = store.lock().ok()?;
                store.authenticate(credential.trim()).ok().map(RequestPrincipal::Agent)
            }
        }
    }
}

struct Endpoint {
    authentication: AuthenticationMode,
    listen_port: u16,
    call: SharedToolCaller,
    stopping: AtomicBool,
    turn: DispatchGate,
    open: Mutex<ConnectionSlots>,
    freed: Condvar,
}

#[derive(Default)]
struct ConnectionSlots {
    count: usize,
    next_id: u64,
    idle: Vec<IdleConnection>,
}

struct IdleConnection {
    id: u64,
    evicted: Arc<AtomicBool>,
}

struct Slot {
    endpoint: Arc<Endpoint>,
    id: u64,
    evicted: Arc<AtomicBool>,
}

enum Capacity {
    Stopping,
    Saturated,
}

// Admission is bounded independently of TCP keep-alive connections.
// Pending writers block *new* readers to prevent read-heavy agent traffic
// from starving updates. Every request retains its permit through the reply,
// preserving the existing stop/drain and per-connection response contracts.
#[derive(Default)]
struct DispatchState {
    readers: usize,
    writer: bool,
    waiting_writers: usize,
    next_read_ticket: u64,
    serving_read_ticket: u64,
    next_write_ticket: u64,
    serving_write_ticket: u64,
}

struct DispatchGate {
    state: Mutex<DispatchState>,
    ready: Condvar,
}

struct DispatchPermit<'a> {
    gate: &'a DispatchGate,
    read: bool,
}

impl DispatchGate {
    fn new() -> Self {
        Self {
            state: Mutex::new(DispatchState::default()),
            ready: Condvar::new(),
        }
    }

    fn acquire(&self, read: bool, stopping: &AtomicBool) -> Option<DispatchPermit<'_>> {
        let mut state = lock(&self.state);
        let ticket = if read {
            let ticket = state.next_read_ticket;
            state.next_read_ticket = state.next_read_ticket.wrapping_add(1);
            ticket
        } else {
            let ticket = state.next_write_ticket;
            state.next_write_ticket = state.next_write_ticket.wrapping_add(1);
            state.waiting_writers += 1;
            ticket
        };
        loop {
            let blocked = if read {
                state.writer
                    || state.waiting_writers != 0
                    || state.readers >= MAX_PARALLEL_READS
                    || ticket != state.serving_read_ticket
            } else {
                state.writer || state.readers != 0 || ticket != state.serving_write_ticket
            };
            if !blocked || stopping.load(Ordering::SeqCst) {
                break;
            }
            state = self.ready.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        if !read {
            state.waiting_writers -= 1;
        }
        if stopping.load(Ordering::SeqCst) {
            self.ready.notify_all();
            return None;
        }
        if read {
            state.readers += 1;
            state.serving_read_ticket = state.serving_read_ticket.wrapping_add(1);
            self.ready.notify_all();
        } else {
            state.writer = true;
        }
        Some(DispatchPermit { gate: self, read })
    }

    fn wake(&self) {
        let _state = lock(&self.state);
        self.ready.notify_all();
    }

    fn drain(&self) {
        let mut state = lock(&self.state);
        while state.writer || state.readers != 0 {
            state = self.ready.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for DispatchPermit<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.gate.state);
        if self.read {
            state.readers -= 1;
        } else {
            state.writer = false;
            state.serving_write_ticket = state.serving_write_ticket.wrapping_add(1);
        }
        self.gate.ready.notify_all();
    }
}

impl Slot {
    fn acquire(endpoint: &Arc<Endpoint>) -> Result<Self, Capacity> {
        let mut slots = lock(&endpoint.open);
        if endpoint.stopping.load(Ordering::SeqCst) {
            return Err(Capacity::Stopping);
        }
        if slots.count >= MAX_CONNECTIONS {
            // A completed HTTP reply is idle and has no tool mutation in
            // progress. Reclaim only that socket; never interrupt active
            // headers, request bodies, tool calls or response writes.
            // Prefer the oldest completed keep-alive. Evicting the newest
            // risks closing the socket before its previous response has
            // even been observed by the client.
            if !slots.idle.is_empty() {
                let idle = slots.idle.remove(0);
                // Portable cooperative wakeup. On Windows, shutdown on a
                // cloned socket does not reliably wake another recv thread.
                // The idle header reader polls the eviction bit every 50 ms.
                idle.evicted.store(true, Ordering::SeqCst);
                let (next, _) = endpoint
                    .freed
                    .wait_timeout_while(slots, RECLAIM_WAIT, |slots| {
                        slots.count >= MAX_CONNECTIONS
                            && !endpoint.stopping.load(Ordering::SeqCst)
                    })
                    .unwrap_or_else(PoisonError::into_inner);
                slots = next;
            }
        }
        if endpoint.stopping.load(Ordering::SeqCst) {
            return Err(Capacity::Stopping);
        }
        if slots.count >= MAX_CONNECTIONS {
            return Err(Capacity::Saturated);
        }
        let id = slots.next_id;
        slots.next_id = slots.next_id.wrapping_add(1);
        slots.count += 1;
        Ok(Self {
            endpoint: Arc::clone(endpoint),
            id,
            evicted: Arc::new(AtomicBool::new(false)),
        })
    }

    fn idle(&self) {
        // Register only between complete replies and the next request head.
        // No duplicated kernel socket or forced TCP reset is necessary.
        let mut slots = lock(&self.endpoint.open);
        if !self.endpoint.stopping.load(Ordering::SeqCst)
            && !self.evicted.load(Ordering::SeqCst)
        {
            slots.idle.push(IdleConnection {
                id: self.id,
                evicted: Arc::clone(&self.evicted),
            });
        }
    }

    fn activate(&self) -> bool {
        let mut slots = lock(&self.endpoint.open);
        slots.idle.retain(|connection| connection.id != self.id);
        !self.evicted.load(Ordering::SeqCst)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut slots = lock(&self.endpoint.open);
        slots.idle.retain(|connection| connection.id != self.id);
        slots.count -= 1;
        self.endpoint.freed.notify_all();
    }
}

impl RunningServer {
    pub fn start(port: u16, token: String, call: SharedToolCaller) -> Result<Self, String> {
        Self::start_with_auth(port, AuthenticationMode::Legacy(token), call)
    }

    /// Host-only opt-in admission with no tools. In particular, do not pass
    /// an unrestricted tool caller after agent credential validation.
    pub(crate) fn start_scoped_deny_all(
        port: u16,
        store: Arc<Mutex<AgentCredentialStore>>,
    ) -> Result<Self, String> {
        let deny: SharedToolCaller = Arc::new(|_name, _args| {
            Err("MCP_AGENT_SCOPE_DENIED".to_owned())
        });
        Self::start_with_auth(port, AuthenticationMode::ScopedDenyAll(store), deny)
    }

    fn start_with_auth(
        port: u16,
        authentication: AuthenticationMode,
        call: SharedToolCaller,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let endpoint = Arc::new(Endpoint {
            authentication,
            listen_port: address.port(),
            call,
            stopping: AtomicBool::new(false),
            turn: DispatchGate::new(),
            open: Mutex::new(ConnectionSlots::default()),
            freed: Condvar::new(),
        });
        let accepted = Arc::clone(&endpoint);
        let accepting = thread::Builder::new()
            .name("aquilum-mcp".to_owned())
            .spawn(move || accept(&listener, &accepted))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            address,
            endpoint,
            accepting,
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    pub fn stop(self) {
        self.endpoint.stopping.store(true, Ordering::SeqCst);
        self.endpoint.turn.wake();
        drop(lock(&self.endpoint.open));
        self.endpoint.freed.notify_all();
        let _ = TcpStream::connect(self.address);
        let _ = self.accepting.join();
        self.endpoint.turn.drain();
    }
}

impl Endpoint {
    fn answer(
        &self,
        body: &str,
        principal: RequestPrincipal,
        connection: &mut Connection,
        keep_alive: bool,
    ) -> Result<bool, Failure> {
        let read = protocol::allows_parallel_read(body);
        let _turn = self
            .turn
            .acquire(read, &self.stopping)
            .ok_or_else(|| refused(503, "MCP-сервер остановлен"))?;
        if self.stopping.load(Ordering::SeqCst) {
            return Err(refused(503, "MCP-сервер остановлен"));
        }
        let output = match principal {
            RequestPrincipal::Legacy => protocol::handle_message(body, self.call.as_ref()),
            RequestPrincipal::Agent(_agent) => protocol::handle_without_tools(body),
        };
        let response = match output {
            Some(payload) => Response::json(payload),
            None => Response::text(202, ""),
        };
        connection.send(&response, keep_alive)?;
        Ok(keep_alive)
    }
}

fn accept(listener: &TcpListener, endpoint: &Arc<Endpoint>) {
    for stream in listener.incoming() {
        if endpoint.stopping.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        let slot = match Slot::acquire(endpoint) {
            Ok(slot) => slot,
            Err(Capacity::Stopping) => return,
            Err(Capacity::Saturated) => {
                // Explicit bounded backpressure instead of holding the accept
                // loop behind 16 occupied sockets for up to 60 seconds.
                if let Ok(mut connection) = Connection::new(&stream) {
                    let _ = stream.set_write_timeout(Some(RECLAIM_WAIT));
                    let _ = connection.send(
                        &Response::text(503, "MCP: все соединения заняты, повторите запрос"),
                        false,
                    );
                }
                continue;
            }
        };
        let _ = thread::Builder::new()
            .name("aquilum-mcp-connection".to_owned())
            .spawn(move || serve(&stream, &slot));
    }
}

fn serve(stream: &TcpStream, slot: &Slot) {
    let Ok(mut connection) = Connection::new(stream) else {
        return;
    };
    let closing = loop {
        match exchange(&mut connection, &slot.endpoint, slot) {
            Ok(true) => {
                if !connection.has_buffered_data() {
                    slot.idle();
                }
            }
            Ok(false) => break Ok(()),
            Err(Failure::Refused(response)) => break connection.send(&response, false),
            Err(Failure::Gone) => return,
        }
    };
    if closing.is_ok() {
        connection.hang_up();
    }
}

fn exchange(connection: &mut Connection, endpoint: &Endpoint, slot: &Slot) -> Result<bool, Failure> {
    let head = connection.read_head(|received| {
        if received {
            slot.activate()
        } else {
            !slot.evicted.load(Ordering::SeqCst)
        }
    })?;
    if !slot.activate() {
        return Err(Failure::Gone);
    }
    let principal = admit(&head, &endpoint.authentication, endpoint.listen_port)?;
    connection.mark_authenticated();
    let body = connection.read_body(&head, MAX_BODY_BYTES)?;
    let body = String::from_utf8(body).map_err(|_| refused(400, "Тело запроса не в UTF-8"))?;
    endpoint.answer(&body, principal, connection, head.keeps_alive())
}
fn admit(
    head: &Head,
    authentication: &AuthenticationMode,
    listen_port: u16,
) -> Result<RequestPrincipal, Failure> {
    if head.method != "POST" {
        let response = Response::text(405, "Поддерживается только POST").allowing("POST");
        return Err(Failure::Refused(response));
    }
    // Loopback binding and Origin checks do not protect against DNS rebinding
    // when an attacker-controlled hostname resolves to 127.0.0.1. Require
    // exactly one literal loopback Host before processing authentication or
    // any MCP tool. The TCP port (if specified) must match this listener.
    if head.header_count("host") != 1
        || head.header("host").is_none_or(|value| value.trim().is_empty())
    {
        return Err(refused(400, "Отсутствует или дублируется Host"));
    }
    if !head
        .header("host")
        .is_some_and(|value| is_loopback_host(value, listen_port))
    {
        return Err(refused(403, "Запрещённый Host"));
    }
    browser_guard::validate(head)?;
    let principal = authentication.authenticate(head)
        .ok_or_else(|| refused(401, "Неверный токен"))?;
    // The legacy HTTP endpoint supports only 2025-06-18. An explicit
    // modern/unknown header cannot silently enable another wire protocol.
    // Missing headers remain a documented legacy-bridge compatibility case.
    if head.header_count("mcp-protocol-version") > 1
        || head
            .header("mcp-protocol-version")
            .is_some_and(|value| value.trim() != protocol::PROTOCOL_VERSION)
    {
        return Err(refused(400, "Неподдерживаемая версия MCP-Protocol-Version"));
    }
    Ok(principal)
}

// The listener is fixed to IPv4 loopback. A literal loopback Host
// allowlist avoids hostname resolution and suffix-trick bypasses. Permit
// absent port for older native HTTP clients, but never a different port.
fn is_loopback_host(value: &str, listen_port: u16) -> bool {
    let value = value.trim().to_ascii_lowercase();
    let suffix = ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .find_map(|host| {
            value
                .strip_prefix(*host)
                .filter(|suffix| suffix.is_empty() || suffix.starts_with(':'))
        });
    let Some(suffix) = suffix else {
        return false;
    };
    if suffix.is_empty() {
        return true;
    }
    let digits = &suffix[1..];
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits.parse::<u16>().ok() == Some(listen_port)
}

fn is_loopback_origin(origin: &str) -> bool {
    let value = origin.trim().to_ascii_lowercase();
    let Some(authority) = value.strip_prefix("http://") else {
        return false;
    };
    if authority.contains('/') || authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((host, port)) if port.is_empty() || is_port(port.trim_start_matches(':')) => host,
            _ => return false,
        },
        None => match authority.split_once(':') {
            Some((host, port)) if is_port(port) => host,
            Some(_) => return false,
            None => authority,
        },
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn is_port(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn authorized(head: &Head, token: &str) -> bool {
    head.header("authorization")
        .and_then(|value| value.trim().split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .is_some_and(|(_, credentials)| equal_in_constant_time(credentials.trim(), token))
}

fn equal_in_constant_time(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    include!("server_admission_tests.rs");
    include!("server_transport_tests.rs");
}
