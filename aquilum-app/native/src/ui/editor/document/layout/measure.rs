#[cfg(test)]
mod near_bench;

use std::ops::Range;

use masonry::core::{BrushIndex, StyleSet};
use masonry::parley::{Alignment, AlignmentOptions, FontContext, LayoutContext};

use crate::ui::editor::markdown::Block;
use super::super::{Document, laid::Laid};

impl Document {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure(&mut self, fcx: &mut FontContext, lcx: &mut LayoutContext<BrushIndex>, styles: &StyleSet, compose: Option<(usize, &str)>, caret: Option<usize>, rebreak: bool, spans: &[Range<usize>], pinned: &[usize], stale: Option<&Range<usize>>, wanted: &mut Vec<String>) -> bool {
        let keep = self.kept();
        let mut line = self.line_height();
        let mut changed = false;
        #[cfg(test)]
        let tracing = aq_trace::enabled();
        #[cfg(test)]
        let (mut built, mut reused, mut skipped, mut rebroken) = (0usize, 0usize, 0usize, 0usize);
        #[cfg(test)]
        let (mut shape_time, mut rebreak_time) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        let (len, mut next) = (self.lines.count(), 0);
        let indices = spans.iter().flat_map(|r| r.clone()).filter(|&i| fresh_index(i, len, &mut next));
        for i in indices {
            let (composing, current, no_wrap) = self.measurement_state(i, compose, caret, rebreak);
            match self.laid.get_mut(i).filter(|_| current) {
                Some(laid) => {
                    #[cfg(test)]
                    if near_bench::eager_reused_near() {
                        std::hint::black_box(near_line(self.placed, || self.heights.near(i, keep), pinned, i));
                    }
                    #[cfg(test)]
                    if tracing {
                        reused += 1;
                    }
                    if rebreak {
                        #[cfg(test)]
                        let begun = tracing.then(std::time::Instant::now);
                        rebreak_measured(laid, self.width, no_wrap);
                        self.heights.set_text(i, laid.height());
                        #[cfg(test)]
                        if let Some(begun) = begun {
                            rebroken += 1;
                            rebreak_time += begun.elapsed();
                        }
                    }
                }
                None => {
                    let near = near_line(self.placed, || self.heights.near(i, keep), pinned, i);
                    if current && !near {
                        #[cfg(test)]
                        if tracing {
                            skipped += 1;
                        }
                        changed |= self.refresh_stale_estimate(i, line, stale);
                    } else {
                        #[cfg(test)]
                        let begun = tracing.then(std::time::Instant::now);
                        let laid = self.lay(i, fcx, lcx, styles, composing, caret);
                        #[cfg(test)]
                        if let Some(begun) = begun {
                            built += 1;
                            shape_time += begun.elapsed();
                        }
                        changed |= self.commit_measured_line(i, laid, near, &mut line, wanted);
                    }
                }
            }
        }
        self.line = line;
        #[cfg(test)]
        near_bench::record_trace(built, reused, skipped, rebroken, shape_time, rebreak_time, tracing);
        changed
    }

    fn refresh_stale_estimate(&mut self, i: usize, line: f64, stale: Option<&Range<usize>>) -> bool {
        if stale.is_some_and(|stale| stale.contains(&i)) {
            let height = self.estimate(i, line);
            self.heights.set_text(i, height)
        } else {
            false
        }
    }

    fn measurement_state<'a>(&self, i: usize, compose: Option<(usize, &'a str)>, caret: Option<usize>, rebreak: bool) -> (Option<(usize, &'a str)>, bool, bool) {
        let range = self.span(i);
        let composing = compose.filter(|(at, _)| range.contains(at) || *at == range.end);
        let moved = self.markdown.is_some() && self.presentation_changed(i, caret);
        let (current, no_wrap) = (composing.is_none() && !moved, rebreak && self.fenced_code(i));
        (composing, current, no_wrap)
    }

    fn commit_measured_line(&mut self, i: usize, laid: Laid, near: bool, line: &mut f64, wanted: &mut Vec<String>) -> bool {
        let changed = self.heights.set_text(i, laid.height());
        if *self.blocks.get(i) == Block::Text && laid.layout.len() == 1 {
            *line = laid.height();
        }
        wanted.extend(laid.decor.links.iter().filter(|l| l.wiki).map(|l| l.target.trim().to_owned()));
        if near { self.laid.insert(i, laid); }
        changed
    }
}

fn fresh_index(i: usize, len: usize, next: &mut usize) -> bool {
    let fresh = i >= *next && i < len;
    *next = (*next).max(i + 1);
    fresh
}

fn rebreak_measured(laid: &mut Laid, width: Option<f32>, no_wrap: bool) {
    let width = width.map(|w| (w - laid.decor.inset as f32).max(0.0));
    laid.layout.break_all_lines(if no_wrap { None } else { width });
    laid.layout.align(Alignment::Start, AlignmentOptions::default());
}

#[inline]
fn near_line(placed: bool, near: impl FnOnce() -> bool, pinned: &[usize], i: usize) -> bool {
    placed && near() || pinned.contains(&i)
}
