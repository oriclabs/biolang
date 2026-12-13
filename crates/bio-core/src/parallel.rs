//! The same work for each of many items, on all processors where there are
//! threads, with a look now and then whether to give up.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The error of a run that was told to stop.
pub const STOPPED: &str = "the run was stopped";

/// Items a thread takes at a time.
const SHARE: usize = 16;

pub struct Run<'a> {
    pub threads: usize,
    /// Asked before every item.
    pub stop: &'a (dyn Fn() -> bool + Sync),
}

impl<'a> Run<'a> {
    /// On every processor there is.
    pub fn new(stop: &'a (dyn Fn() -> bool + Sync)) -> Self {
        #[cfg(target_arch = "wasm32")]
        let threads = 1;
        #[cfg(not(target_arch = "wasm32"))]
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        Self { threads, stop }
    }

    /// `answer` for 0 to `n` - 1, in that order however many threads there
    /// are.
    pub fn each<T: Send>(
        &self,
        n: usize,
        answer: impl Fn(usize) -> T + Sync,
    ) -> Result<Vec<T>, String> {
        let part = |from: usize, to: usize| -> Option<Vec<T>> {
            (from..to)
                .map(|i| (!(self.stop)()).then(|| answer(i)))
                .collect()
        };
        let threads = self.threads.min(n.div_ceil(SHARE));
        if threads <= 1 {
            return part(0, n).ok_or_else(|| STOPPED.to_string());
        }
        let next = AtomicUsize::new(0);
        let starved = crate::starved::current();
        let mut parts: Vec<(usize, Option<Vec<T>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        starved.install();
                        let mut mine = Vec::new();
                        loop {
                            let from = next.fetch_add(SHARE, Ordering::Relaxed);
                            if from >= n {
                                return mine;
                            }
                            let done = part(from, (from + SHARE).min(n));
                            let stopped = done.is_none();
                            mine.push((from, done));
                            if stopped {
                                return mine;
                            }
                        }
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        });
        parts.sort_by_key(|(from, _)| *from);
        let mut out = Vec::with_capacity(n);
        for (_, part) in parts {
            out.extend(part.ok_or_else(|| STOPPED.to_string())?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_come_in_order_and_a_stop_is_an_error() {
        for threads in [1, 2, 7] {
            let run = Run {
                threads,
                stop: &|| false,
            };
            let got = run.each(1000, |i| i * i).unwrap();
            assert!(got.iter().enumerate().all(|(i, v)| *v == i * i));
            assert!(run.each(0, |i| i).unwrap().is_empty());
            let asked = AtomicUsize::new(0);
            let stopping = Run {
                threads,
                stop: &|| asked.fetch_add(1, Ordering::Relaxed) > 100,
            };
            assert_eq!(stopping.each(1000, |i| i), Err(STOPPED.to_string()));
            assert!(asked.load(Ordering::Relaxed) < 150);
        }
    }
}
