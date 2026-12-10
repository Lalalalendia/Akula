    use super::{compute, MIN_NODE_GAP, NODE_SPACING, ORPHAN_SPACING};

    fn distance(positions: &[f32], left: usize, right: usize) -> f32 {
        let dx = positions[left * 2] - positions[right * 2];
        let dy = positions[left * 2 + 1] - positions[right * 2 + 1];
        dx.hypot(dy)
    }

    fn closest(positions: &[f32]) -> f32 {
        let count = positions.len() / 2;
        let mut closest = f32::INFINITY;
        for left in 0..count {
            for right in (left + 1)..count {
                closest = closest.min(distance(positions, left, right));
            }
        }
        closest
    }

    #[test]
    fn the_promised_gap_clears_the_widest_node_the_renderer_draws() {
        let min_spread = 0.6;
        let node_gap_share = 0.49;
        let tightest_gap = MIN_NODE_GAP * min_spread;
        let widest_node_diameter = tightest_gap * node_gap_share * 2.0;

        assert!(
            tightest_gap > widest_node_diameter,
            "the renderer caps a node at MIN_NODE_GAP * spread * NODE_GAP_SHARE from
             nodeMetrics.ts, so two of them ({widest_node_diameter}) must stay inside
             the promised gap at the tightest spread ({tightest_gap})"
        );
    }

    #[test]
    fn a_dense_hub_never_lets_its_notes_land_on_each_other() {
        let mut edges = Vec::new();
        for note in 1..60u32 {
            edges.push(0);
            edges.push(note);
        }

        let positions = compute(60, &edges, 1.0);

        assert!(
            closest(&positions) as f64 > MIN_NODE_GAP * 0.9,
            "notes overlap: {} against a promised gap of {}",
            closest(&positions),
            MIN_NODE_GAP
        );
    }

    #[test]
    fn a_tight_mesh_keeps_the_promised_gap() {
        let mut edges = Vec::new();
        for note in 0..40u32 {
            for other in (note + 1)..40u32 {
                if (note + other) % 3 == 0 {
                    edges.push(note);
                    edges.push(other);
                }
            }
        }

        let positions = compute(40, &edges, 1.0);

        assert!(
            closest(&positions) as f64 > MIN_NODE_GAP * 0.9,
            "notes overlap: {}",
            closest(&positions)
        );
    }

    #[test]
    fn a_path_keeps_its_ends_further_apart_than_its_neighbours() {
        let edges = [0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7];

        let positions = compute(8, &edges, 1.0);

        assert!(distance(&positions, 0, 7) > distance(&positions, 0, 1));
    }

    #[test]
    fn layout_is_reproducible() {
        let edges = [0, 1, 1, 2, 2, 3, 3, 0, 3, 4];

        assert_eq!(compute(6, &edges, 1.0), compute(6, &edges, 1.0));
    }

    #[test]
    fn every_node_receives_a_finite_position() {
        let edges = [0, 1, 1, 2, 5, 6];

        let positions = compute(9, &edges, 1.0);

        assert_eq!(positions.len(), 18);
        assert!(positions.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn disconnected_groups_do_not_overlap_the_core() {
        let edges = [0, 1, 1, 2, 2, 3, 3, 0, 0, 2];

        let positions = compute(6, &edges, 1.0);
        let core = (0..4)
            .map(|node| positions[node * 2].hypot(positions[node * 2 + 1]))
            .fold(0.0f32, f32::max);
        let satellite = positions[8].hypot(positions[9]);

        assert!(satellite > core);
    }

    #[test]
    fn notes_without_links_stay_next_to_the_core() {
        let edges = grid(6);
        let linked = 36;
        let orphans = 200;

        let positions = compute(linked + orphans, &edges, 1.0);
        let core = (0..linked)
            .map(|node| positions[node * 2].hypot(positions[node * 2 + 1]))
            .fold(0.0f32, f32::max);
        let farthest = (linked..linked + orphans)
            .map(|node| positions[node * 2].hypot(positions[node * 2 + 1]))
            .fold(0.0f32, f32::max);

        let mut lonely = 0;
        for node in linked..linked + orphans {
            let closest = (linked..linked + orphans)
                .filter(|other| *other != node)
                .map(|other| distance(&positions, node, other))
                .fold(f32::INFINITY, f32::min);
            if closest > ORPHAN_SPACING as f32 * 2.0 {
                lonely += 1;
            }
        }

        assert!(farthest > core);
        assert!(
            farthest < core + ORPHAN_SPACING as f32 * 10.0,
            "orphans reached {farthest} while the core ends at {core}"
        );
        assert_eq!(lonely, 0, "some notes without links ended up far from the rest");
    }

    #[test]
    fn small_islands_sit_inside_the_belt_of_lonely_notes() {
        let mut edges = grid(4);
        edges.extend_from_slice(&[16, 17, 18, 19]);
        let total = 60;

        let positions = compute(total, &edges, 1.0);
        let radius = |node: usize| positions[node * 2].hypot(positions[node * 2 + 1]);
        let islands = (16..20).map(radius).sum::<f32>() / 4.0;
        let lonely = (20..total).map(radius).sum::<f32>() / (total - 20) as f32;

        assert!(
            islands < lonely,
            "islands sit at {islands} on average while lonely notes sit at {lonely}"
        );
    }

    #[test]
    fn the_belt_never_lets_two_groups_collide() {
        let mut edges = grid(8);
        let mut next = 64u32;
        for island in 0..9u32 {
            let size = 2 + island % 8;
            for member in 1..size {
                edges.push(next);
                edges.push(next + member);
            }
            next += size;
        }
        let total = next as usize + 120;

        let positions = compute(total, &edges, 1.0);

        assert!(
            closest(&positions) > MIN_NODE_GAP as f32,
            "the belt packed two notes {} apart, closer than the promised {MIN_NODE_GAP}",
            closest(&positions)
        );
    }

    #[test]
    fn an_empty_graph_yields_no_positions() {
        assert!(compute(0, &[], 1.0).is_empty());
    }

    fn grid(side: u32) -> Vec<u32> {
        let mut edges = Vec::new();
        for row in 0..side {
            for column in 0..side {
                let node = row * side + column;
                if column + 1 < side {
                    edges.push(node);
                    edges.push(node + 1);
                }
                if row + 1 < side {
                    edges.push(node);
                    edges.push(node + side);
                }
            }
        }
        edges
    }

    #[test]
    fn a_grid_graph_spreads_in_both_directions() {
        let side = 8;
        let count = (side * side) as usize;

        let positions = compute(count, &grid(side), 1.0);
        let width = extent(&positions, 0);
        let height = extent(&positions, 1);

        assert!(
            width / height < 3.0 && height / width < 3.0,
            "layout collapsed towards a line: {width} by {height}"
        );
    }

    #[test]
    fn no_two_nodes_end_up_on_top_of_each_other() {
        let side = 6;
        let count = (side * side) as usize;

        let positions = compute(count, &grid(side), 1.0);
        let mut closest = f32::INFINITY;
        for left in 0..count {
            for right in (left + 1)..count {
                closest = closest.min(distance(&positions, left, right));
            }
        }

        assert!(closest > 0.3, "nodes are only {closest} apart");
    }

    #[test]
    fn edge_length_is_normalized_regardless_of_graph_size() {
        let small = compute(36, &grid(6), 1.0);
        let large = compute(144, &grid(12), 1.0);

        let small_spacing = median_neighbour_gap(&small, &grid(6));
        let large_spacing = median_neighbour_gap(&large, &grid(12));

        assert!((small_spacing - NODE_SPACING as f32).abs() < 0.2);
        assert!((large_spacing - NODE_SPACING as f32).abs() < 0.2);
    }

    #[test]
    fn repulsion_widens_the_gap_between_neighbours() {
        let edges = grid(6);

        let tight = median_neighbour_gap(&compute(36, &edges, 0.6), &edges);
        let loose = median_neighbour_gap(&compute(36, &edges, 2.5), &edges);

        assert!(loose > tight * 3.0, "{tight} against {loose}");
        assert!(tight > 0.5, "neighbours must never collapse onto each other: {tight}");
    }

    fn median_neighbour_gap(positions: &[f32], edges: &[u32]) -> f32 {
        let mut lengths = edges
            .chunks_exact(2)
            .map(|pair| distance(positions, pair[0] as usize, pair[1] as usize))
            .collect::<Vec<_>>();
        lengths.sort_by(f32::total_cmp);
        lengths[lengths.len() / 2]
    }

    fn extent(positions: &[f32], axis: usize) -> f32 {
        let values = positions.iter().skip(axis).step_by(2);
        let min = values.clone().fold(f32::INFINITY, |left, right| left.min(*right));
        let max = values.fold(f32::NEG_INFINITY, |left, right| left.max(*right));
        (max - min).max(1e-6)
    }
