use super::adjacency::{components, Adjacency};
use super::force;
use super::separate;
use std::collections::HashMap;
use std::f64::consts::PI;

const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
const POWER_ITERATIONS: usize = 96;
const ORPHAN_SPACING: f64 = 1.2;
const NODE_SPACING: f64 = 1.0;
const REFINEMENT_TICKS: usize = 120;
const MIN_NODE_GAP: f64 = 0.6;
const SEPARATION_PASSES: usize = 96;
const LARGE_COMPONENT: usize = 20_000;
const MIN_SPREAD: f64 = 0.6;
const MAX_SPREAD: f64 = 2.5;

pub fn compute(node_count: usize, edges: &[u32], repulsion: f64) -> Vec<f32> {
    let mut positions = vec![0.0f32; node_count * 2];
    if node_count == 0 {
        return positions;
    }
    let adjacency = Adjacency::build(node_count, edges);
    let groups = group_by_component(node_count, edges);
    let (core, rest) = groups.split_first().expect("at least one component");
    let (orphans, clusters): (Vec<_>, Vec<_>) =
        rest.iter().partition(|members| members.len() == 1);
    let core_radius = place_core(core, &adjacency, repulsion, &mut positions);
    place_belt(&clusters, &orphans, &adjacency, repulsion, core_radius, &mut positions);
    clear_the_promised_gap(&mut positions);
    let spread = repulsion.clamp(MIN_SPREAD, MAX_SPREAD) as f32;
    for value in positions.iter_mut() {
        *value *= spread;
    }
    positions
}

fn clear_the_promised_gap(positions: &mut [f32]) {
    let mut relaxed = positions.iter().map(|value| f64::from(*value)).collect::<Vec<_>>();
    separate::separate(&mut relaxed, MIN_NODE_GAP, SEPARATION_PASSES);
    for (slot, value) in relaxed.iter().enumerate() {
        positions[slot] = *value as f32;
    }
}

fn group_by_component(node_count: usize, edges: &[u32]) -> Vec<Vec<u32>> {
    let labels = components(node_count, edges);
    let mut groups = HashMap::<u32, Vec<u32>>::new();
    for (node, label) in labels.iter().enumerate() {
        groups.entry(*label).or_default().push(node as u32);
    }
    let mut groups = groups.into_values().collect::<Vec<_>>();
    groups.sort_unstable_by(|left, right| {
        right
            .len()
            .cmp(&left.len())
            .then_with(|| left[0].cmp(&right[0]))
    });
    groups
}

fn place_core(
    members: &[u32],
    adjacency: &Adjacency,
    repulsion: f64,
    positions: &mut [f32],
) -> f64 {
    if members.len() < 3 {
        return place_ring(members, 0.0, 0.0, NODE_SPACING, positions);
    }
    let spread = NODE_SPACING * (members.len() as f64).sqrt() * 0.75;
    let Some(coordinates) = shaped_component(members, adjacency, spread, repulsion) else {
        return place_ring(members, 0.0, 0.0, spread, positions);
    };
    let mut radius = 0.0f64;
    for (slot, node) in members.iter().enumerate() {
        let (x, y) = (coordinates[slot * 2], coordinates[slot * 2 + 1]);
        positions[*node as usize * 2] = x as f32;
        positions[*node as usize * 2 + 1] = y as f32;
        radius = radius.max(x.hypot(y));
    }
    radius
}

fn shaped_component(
    members: &[u32],
    adjacency: &Adjacency,
    spread: f64,
    repulsion: f64,
) -> Option<Vec<f64>> {
    let mut coordinates = pivot_mds(members, adjacency)?;
    let scale = spread / rms_radius(&coordinates).max(f64::EPSILON);
    for value in coordinates.iter_mut() {
        *value *= scale;
    }
    let ticks = if members.len() > LARGE_COMPONENT {
        REFINEMENT_TICKS / 4
    } else {
        REFINEMENT_TICKS
    };
    let edges = local_edges(members, adjacency);
    force::refine(
        &mut coordinates,
        &edges,
        &force::Settings {
            ticks,
            spacing: NODE_SPACING,
            repulsion,
        },
    );
    normalize_spacing(&mut coordinates, &edges);
    separate::separate(&mut coordinates, MIN_NODE_GAP, SEPARATION_PASSES);
    recenter(&mut coordinates);
    Some(coordinates)
}

fn normalize_spacing(coordinates: &mut [f64], edges: &[(u32, u32)]) {
    let mut lengths = edges
        .iter()
        .map(|(left, right)| {
            let dx = coordinates[*left as usize * 2] - coordinates[*right as usize * 2];
            let dy = coordinates[*left as usize * 2 + 1] - coordinates[*right as usize * 2 + 1];
            dx.hypot(dy)
        })
        .filter(|length| *length > f64::EPSILON)
        .collect::<Vec<_>>();
    if lengths.is_empty() {
        return;
    }
    lengths.sort_by(f64::total_cmp);
    let scale = NODE_SPACING / lengths[lengths.len() / 2];
    for value in coordinates.iter_mut() {
        *value *= scale;
    }
}

fn local_edges(members: &[u32], adjacency: &Adjacency) -> Vec<(u32, u32)> {
    let mut local = HashMap::<u32, u32>::with_capacity(members.len());
    for (slot, node) in members.iter().enumerate() {
        local.insert(*node, slot as u32);
    }
    let mut edges = Vec::new();
    for (slot, node) in members.iter().enumerate() {
        for neighbour in adjacency.neighbours(*node) {
            let Some(other) = local.get(neighbour).copied() else {
                continue;
            };
            if other as usize > slot {
                edges.push((slot as u32, other));
            }
        }
    }
    edges
}

fn recenter(coordinates: &mut [f64]) {
    let count = (coordinates.len() / 2).max(1) as f64;
    let mut center_x = 0.0;
    let mut center_y = 0.0;
    for pair in coordinates.chunks_exact(2) {
        center_x += pair[0];
        center_y += pair[1];
    }
    center_x /= count;
    center_y /= count;
    for pair in coordinates.chunks_exact_mut(2) {
        pair[0] -= center_x;
        pair[1] -= center_y;
    }
}

fn place_belt(
    clusters: &[&Vec<u32>],
    orphans: &[&Vec<u32>],
    adjacency: &Adjacency,
    repulsion: f64,
    core_radius: f64,
    positions: &mut [f32],
) {
    let inner = core_radius + MIN_NODE_GAP;
    let mut filled = 0.0;
    let mut seat = 0usize;
    for members in clusters {
        let spread = NODE_SPACING * (members.len() as f64).sqrt() * 0.6;
        let shape = shaped_component(members, adjacency, spread, repulsion);
        let own = match &shape {
            Some(coordinates) => outer_radius(coordinates),
            None => spread.max(NODE_SPACING),
        };
        let radius = seat_radius(inner, &mut filled, own);
        let angle = seat as f64 * GOLDEN_ANGLE;
        let center_x = radius * angle.cos();
        let center_y = radius * angle.sin();
        seat += 1;
        match shape {
            Some(coordinates) => {
                for (index, node) in members.iter().enumerate() {
                    positions[*node as usize * 2] = (center_x + coordinates[index * 2]) as f32;
                    positions[*node as usize * 2 + 1] =
                        (center_y + coordinates[index * 2 + 1]) as f32;
                }
            }
            None => {
                place_ring(members, center_x, center_y, own, positions);
            }
        }
    }
    for members in orphans {
        let radius = seat_radius(inner, &mut filled, 0.0);
        let angle = seat as f64 * GOLDEN_ANGLE;
        let node = members[0] as usize;
        positions[node * 2] = (radius * angle.cos()) as f32;
        positions[node * 2 + 1] = (radius * angle.sin()) as f32;
        seat += 1;
    }
}

fn outer_radius(coordinates: &[f64]) -> f64 {
    coordinates
        .chunks_exact(2)
        .map(|pair| pair[0].hypot(pair[1]))
        .fold(0.0f64, f64::max)
}

fn seat_radius(inner: f64, filled: &mut f64, own: f64) -> f64 {
    let footprint = (own * 2.0 + ORPHAN_SPACING).powi(2);
    let packed = (inner * inner + (*filled + footprint * 0.5) / PI).sqrt();
    let radius = packed.max(inner + own);
    *filled = PI * (radius * radius - inner * inner) + footprint * 0.5;
    radius
}

fn place_ring(
    members: &[u32],
    center_x: f64,
    center_y: f64,
    radius: f64,
    positions: &mut [f32],
) -> f64 {
    if members.len() == 1 {
        positions[members[0] as usize * 2] = center_x as f32;
        positions[members[0] as usize * 2 + 1] = center_y as f32;
        return radius;
    }
    for (slot, node) in members.iter().enumerate() {
        let angle = slot as f64 / members.len() as f64 * PI * 2.0;
        positions[*node as usize * 2] = (center_x + radius * angle.cos()) as f32;
        positions[*node as usize * 2 + 1] = (center_y + radius * angle.sin()) as f32;
    }
    radius
}

fn rms_radius(coordinates: &[f64]) -> f64 {
    let squares: f64 = coordinates.iter().map(|value| value * value).sum();
    (squares / (coordinates.len() / 2).max(1) as f64).sqrt()
}

fn pivot_mds(members: &[u32], adjacency: &Adjacency) -> Option<Vec<f64>> {
    let size = members.len();
    if size < 3 {
        return None;
    }
    let pivot_count = if size > 200_000 { 16 } else { 32 }.min(size);
    let mut local = HashMap::<u32, u32>::with_capacity(size);
    for (slot, node) in members.iter().enumerate() {
        local.insert(*node, slot as u32);
    }

    let mut distances = vec![0u32; pivot_count * size];
    let mut spacing = vec![u32::MAX; size];
    let mut pivot = 0usize;
    for round in 0..pivot_count {
        let slice = &mut distances[round * size..(round + 1) * size];
        breadth_first(members[pivot], adjacency, &local, slice);
        for (nearest, distance) in spacing.iter_mut().zip(slice.iter()) {
            *nearest = (*nearest).min(*distance);
        }
        if round + 1 < pivot_count {
            pivot = farthest_slot(&spacing);
        }
    }

    let squared = distances
        .iter()
        .map(|value| (*value as f64) * (*value as f64))
        .collect::<Vec<_>>();
    let column_means = (0..pivot_count)
        .map(|round| squared[round * size..(round + 1) * size].iter().sum::<f64>() / size as f64)
        .collect::<Vec<_>>();
    let grand_mean = column_means.iter().sum::<f64>() / pivot_count as f64;

    let mut gram = vec![0.0f64; pivot_count * pivot_count];
    let mut row = vec![0.0f64; pivot_count];
    for slot in 0..size {
        centered_row(&squared, size, pivot_count, slot, &column_means, grand_mean, &mut row);
        for left in 0..pivot_count {
            for right in left..pivot_count {
                gram[left * pivot_count + right] += row[left] * row[right];
            }
        }
    }
    for left in 0..pivot_count {
        for right in 0..left {
            gram[left * pivot_count + right] = gram[right * pivot_count + left];
        }
    }

    let (first, dominant) = leading_eigenpair(&gram, pivot_count)?;
    let second = leading_eigenpair(&deflate(&gram, pivot_count, &first, dominant), pivot_count)
        .map(|(vector, _)| orthogonalize(vector, &first))
        .unwrap_or_else(|| perpendicular(&first));

    let mut coordinates = vec![0.0f64; size * 2];
    for slot in 0..size {
        centered_row(&squared, size, pivot_count, slot, &column_means, grand_mean, &mut row);
        let mut x = 0.0;
        let mut y = 0.0;
        for round in 0..pivot_count {
            x += row[round] * first[round];
            y += row[round] * second[round];
        }
        coordinates[slot * 2] = x;
        coordinates[slot * 2 + 1] = y;
    }
    Some(coordinates)
}

fn centered_row(
    squared: &[f64],
    size: usize,
    pivot_count: usize,
    slot: usize,
    column_means: &[f64],
    grand_mean: f64,
    row: &mut [f64],
) {
    let mut row_mean = 0.0;
    for round in 0..pivot_count {
        row_mean += squared[round * size + slot];
    }
    row_mean /= pivot_count as f64;
    for round in 0..pivot_count {
        row[round] =
            -0.5 * (squared[round * size + slot] - row_mean - column_means[round] + grand_mean);
    }
}

fn farthest_slot(spacing: &[u32]) -> usize {
    spacing
        .iter()
        .enumerate()
        .max_by_key(|(slot, distance)| (**distance, usize::MAX - slot))
        .map(|(slot, _)| slot)
        .unwrap_or_default()
}

fn breadth_first(
    source: u32,
    adjacency: &Adjacency,
    local: &HashMap<u32, u32>,
    distances: &mut [u32],
) {
    distances.fill(u32::MAX);
    let mut queue = Vec::with_capacity(distances.len());
    distances[local[&source] as usize] = 0;
    queue.push(source);
    let mut head = 0;
    let mut depth = 0;
    while head < queue.len() {
        let node = queue[head];
        head += 1;
        let node_depth = distances[local[&node] as usize];
        for neighbour in adjacency.neighbours(node) {
            let Some(slot) = local.get(neighbour) else {
                continue;
            };
            if distances[*slot as usize] != u32::MAX {
                continue;
            }
            distances[*slot as usize] = node_depth + 1;
            depth = depth.max(node_depth + 1);
            queue.push(*neighbour);
        }
    }
    let unreachable = depth + 1;
    for distance in distances.iter_mut() {
        if *distance == u32::MAX {
            *distance = unreachable;
        }
    }
}

fn leading_eigenpair(matrix: &[f64], size: usize) -> Option<(Vec<f64>, f64)> {
    let mut vector = (0..size)
        .map(|index| (index as f64 * 0.6180339887).fract() + 0.5)
        .collect::<Vec<_>>();
    normalize(&mut vector)?;
    let mut product = vec![0.0f64; size];
    for _ in 0..POWER_ITERATIONS {
        multiply(matrix, size, &vector, &mut product);
        std::mem::swap(&mut vector, &mut product);
        normalize(&mut vector)?;
    }
    multiply(matrix, size, &vector, &mut product);
    let value = vector
        .iter()
        .zip(&product)
        .map(|(left, right)| left * right)
        .sum::<f64>();
    Some((vector, value))
}

fn multiply(matrix: &[f64], size: usize, vector: &[f64], product: &mut [f64]) {
    for row in 0..size {
        product[row] = (0..size)
            .map(|column| matrix[row * size + column] * vector[column])
            .sum();
    }
}

fn deflate(matrix: &[f64], size: usize, vector: &[f64], value: f64) -> Vec<f64> {
    let mut deflated = matrix.to_vec();
    for row in 0..size {
        for column in 0..size {
            deflated[row * size + column] -= value * vector[row] * vector[column];
        }
    }
    deflated
}

fn orthogonalize(mut vector: Vec<f64>, basis: &[f64]) -> Vec<f64> {
    if project_and_normalize(&mut vector, basis).is_none() {
        return perpendicular(basis);
    }
    vector
}

fn perpendicular(basis: &[f64]) -> Vec<f64> {
    let mut vector = (0..basis.len())
        .map(|index| if index % 2 == 0 { 1.0 } else { -1.0 })
        .collect::<Vec<f64>>();
    project_and_normalize(&mut vector, basis);
    vector
}

fn project_and_normalize(vector: &mut [f64], basis: &[f64]) -> Option<()> {
    let projection: f64 = vector
        .iter()
        .zip(basis)
        .map(|(value, base)| value * base)
        .sum();
    for (value, base) in vector.iter_mut().zip(basis) {
        *value -= projection * base;
    }
    normalize(vector)
}

fn normalize(vector: &mut [f64]) -> Option<()> {
    let length = vector.iter().map(|value| value * value).sum::<f64>().sqrt();
    if !length.is_finite() || length < 1e-12 {
        return None;
    }
    for value in vector.iter_mut() {
        *value /= length;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    include!("layout_tests.rs");
}

#[cfg(test)]
mod repulsion {
    use super::compute;

    fn two_stars() -> Vec<u32> {
        let mut edges = Vec::new();
        for hub in [0u32, 10] {
            for leaf in 1..=9 {
                edges.push(hub);
                edges.push(hub + leaf);
            }
        }
        edges.push(0);
        edges.push(10);
        edges
    }

    fn spread_relative_to_links(strength: f64) -> f32 {
        let edges = two_stars();
        let positions = compute(20, &edges, strength);
        let mut extent = 0.0f32;
        for left in 0..20 {
            for right in (left + 1)..20 {
                let dx = positions[left * 2] - positions[right * 2];
                let dy = positions[left * 2 + 1] - positions[right * 2 + 1];
                extent = extent.max(dx.hypot(dy));
            }
        }
        let mut lengths = edges
            .chunks_exact(2)
            .map(|pair| {
                let dx = positions[pair[0] as usize * 2] - positions[pair[1] as usize * 2];
                let dy = positions[pair[0] as usize * 2 + 1] - positions[pair[1] as usize * 2 + 1];
                dx.hypot(dy)
            })
            .collect::<Vec<_>>();
        lengths.sort_by(f32::total_cmp);
        extent / lengths[lengths.len() / 2]
    }

    #[test]
    fn stronger_repulsion_spreads_the_graph_relative_to_its_links() {
        let weak = spread_relative_to_links(0.2);
        let strong = spread_relative_to_links(1.5);

        assert!(
            strong > weak * 1.1,
            "repulsion has no visible effect: {weak} against {strong}"
        );
    }
}
