use super::{Fault, Reply, Response, REPLY, fields::{self, Decoder}, frame::{invalid, read_frame, write_frame}};
use std::io::{self, Read, Write};

pub fn write_reply(writer: &mut impl Write, reply: &Reply) -> io::Result<()> {
    let mut body = Vec::new();
    match &reply.response {
        Response::Listed(names) => { body.push(0); fields::names(&mut body, names)?; }
        Response::Selected(status) => { body.push(1); fields::status(&mut body, status)?; }
        Response::Status(status) => { body.push(2); fields::status(&mut body, status)?; }
        Response::Accepted(value) => { body.push(3); body.push(u8::from(*value)); }
        Response::Cleared => body.push(4),
        Response::Error(Fault::Contract(error)) => { body.push(5); fields::error(&mut body, *error); }
        Response::Error(Fault::Native) => body.push(6),
        Response::Error(Fault::Stale) => body.push(7),
        Response::Confirmed => body.push(8),
        Response::Ready => body.push(9), Response::Mixer(answer)=>{body.push(10);fields::write_mixer_answer(&mut body,answer)?;}
    }
    write_frame(writer, REPLY, reply.id, &body)
}

pub fn read_reply(reader: &mut impl Read) -> io::Result<Option<Reply>> {
    let Some((id, body)) = read_frame(reader, REPLY)? else { return Ok(None); };
    let mut r = Decoder(&body);
    let response = decode_response(&mut r)?;
    r.finish()?;
    Ok(Some(Reply { id, response }))
}

fn decode_response(r: &mut Decoder<'_>) -> io::Result<Response> {
    Ok(match r.byte()? {
        0 => Response::Listed(r.names()?),
        1 => Response::Selected(r.status()?),
        2 => Response::Status(r.status()?),
        3 => Response::Accepted(r.boolean()?),
        4 => Response::Cleared,
        5 => Response::Error(Fault::Contract(r.error()?)),
        6 => Response::Error(Fault::Native),
        7 => Response::Error(Fault::Stale),
        8 => Response::Confirmed,
        9 => Response::Ready, 10=>Response::Mixer(r.mixer_answer()?),
        _ => return Err(invalid("unknown music IPC response")),
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_reject_unknown_codes_invalid_scalars_and_trailing_bytes() {
        for (body, message) in [
            (&[255u8][..], "unknown music IPC response"),
            (&[3, 2][..], "invalid boolean"),
            (&[4, 0][..], "trailing music IPC bytes"),
            (&[3][..], "truncated music IPC field"),
        ] {
            let mut frame = Vec::new();
            write_frame(&mut frame, REPLY, 1, body).unwrap();
            let error = read_reply(&mut frame.as_slice()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), message);
        }
    }
}
