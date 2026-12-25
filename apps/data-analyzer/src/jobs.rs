//! Work done on other threads, so the window never freezes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use da_analysis::layout::{Layout, Next, only_linked};
use da_core::Network;
use eframe::egui;

/// How often a running layout shows its places so far.
const SHOW_EVERY: Duration = Duration::from_millis(100);

/// Something that gives one answer when it's done.
pub struct Job<T> {
    receiver: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Job<T> {
    /// Run `work` on its own thread, and wake the window when it's done.
    pub fn start(
        ctx: &egui::Context,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (send, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Fails only if the app stopped waiting.
            let _ = send.send(work());
            ctx.request_repaint();
        });
        Self { receiver }
    }

    /// The answer, once it's there.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            // The thread panicked; its message is on the terminal.
            Err(TryRecvError::Disconnected) => Some(Err("something went wrong".into())),
        }
    }
}

/// Do work that uses many cores, leaving one for the window.
pub fn on_spare_cores<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(cores.saturating_sub(1).max(1))
        .build();
    match pool {
        Ok(pool) => pool.install(work),
        Err(_) => work(),
    }
}

/// What a layout has to say. Only the newest matters, so there's one slot
/// rather than a queue that could fill up behind a hidden window.
#[derive(Default)]
struct News {
    step: u32,
    places: Option<Vec<[f32; 4]>>,
    finished: bool,
}

/// A layout being worked out.
pub struct LayoutJob {
    news: Arc<Mutex<News>>,
    stop: Arc<AtomicBool>,
    steps: u32,
}

/// What [`LayoutJob::poll`] found.
pub struct LayoutNews {
    /// New places for the nodes, if there are any.
    pub places: Option<Vec<[f32; 4]>>,
    /// Whether that was the last of it.
    pub finished: bool,
}

impl LayoutJob {
    /// Start laying out `network`, in the directions (x, y, z) that are free. With
    /// `linked_only`, nodes without links stay out of it, in the middle.
    pub fn start(
        ctx: &egui::Context,
        network: Arc<Network>,
        free: [bool; 3],
        linked_only: bool,
    ) -> Self {
        let layout = Layout {
            free,
            ..Layout::default()
        };
        let job = Self {
            news: Arc::default(),
            stop: Arc::default(),
            steps: layout.steps,
        };
        let (news, stop, ctx) = (job.news.clone(), job.stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut shown = Instant::now();
            let some = linked_only.then(|| only_linked(&network.graph));
            let graph = some.as_ref().map_or(&network.graph, |(_, graph)| graph);
            // Back to one place for every node.
            let for_all = |places: Vec<[f32; 4]>| match &some {
                None => places,
                Some((nodes, _)) => {
                    let mut all = vec![[0.0; 4]; network.names.len()];
                    for (&node, place) in nodes.iter().zip(places) {
                        all[node as usize] = place;
                    }
                    all
                }
            };
            let work = || {
                layout.run(graph, |step, so_far| {
                    let places = (shown.elapsed() > SHOW_EVERY).then(|| for_all(so_far()));
                    if places.is_some() {
                        shown = Instant::now();
                    }
                    let fresh = places.is_some();
                    let mut news = news.lock().expect("no thread panicked");
                    news.step = step;
                    if fresh {
                        news.places = places;
                        ctx.request_repaint();
                    }
                    if stop.load(Ordering::Relaxed) {
                        Next::Stop
                    } else {
                        Next::Continue
                    }
                })
            };
            let places = on_spare_cores(work);
            let mut news = news.lock().expect("no thread panicked");
            news.places = Some(for_all(places));
            news.finished = true;
            drop(news);
            ctx.request_repaint();
        });
        job
    }

    /// Ask it to finish early, keeping the places so far.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// From 0 to 1.
    pub fn progress(&self) -> f32 {
        let step = self.news.lock().map_or(0, |n| n.step);
        step as f32 / self.steps as f32
    }

    /// What's new since last time.
    pub fn poll(&self) -> LayoutNews {
        match self.news.lock() {
            Ok(mut news) => LayoutNews {
                places: news.places.take(),
                finished: news.finished,
            },
            // The thread panicked; its message is on the terminal.
            Err(_) => LayoutNews {
                places: None,
                finished: true,
            },
        }
    }
}

impl Drop for LayoutJob {
    /// Nobody is waiting any more, so don't keep the processor busy.
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use da_core::generate::Planted;

    use super::*;

    fn wait(job: &LayoutJob) -> Vec<[f32; 4]> {
        let mut places = Vec::new();
        for _ in 0..3_000 {
            let news = job.poll();
            places = news.places.unwrap_or(places);
            if news.finished {
                return places;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the layout never finished");
    }

    fn network(nodes: u32) -> Arc<Network> {
        let planted = Planted {
            nodes,
            links: nodes * 3,
            communities: 4,
            ..Planted::default()
        };
        Arc::new(planted.generate().unwrap().into())
    }

    #[test]
    fn a_layout_finishes() {
        let job = LayoutJob::start(&egui::Context::default(), network(300), [true; 3], false);
        assert_eq!(wait(&job).len(), 300);
        assert_eq!(job.progress(), 1.0);
    }

    #[test]
    fn a_layout_can_skip_nodes_without_links() {
        let mut network = (*network(300)).clone();
        // 300 nodes with links, and 50 without.
        network.graph = da_core::Graph::new(350, network.graph.links().to_vec()).unwrap();
        network.names = (0..350).map(|i| i.to_string()).collect();
        let is_linked = |n: usize| network.degree(n as u32) > 0;
        let job = LayoutJob::start(
            &egui::Context::default(),
            network.clone().into(),
            [true; 3],
            true,
        );
        let places = wait(&job);
        assert_eq!(places.len(), 350);
        assert!((0..350).all(|n| (places[n] != [0.0; 4]) == is_linked(n)));
    }

    #[test]
    fn a_layout_can_be_stopped() {
        let job = LayoutJob::start(&egui::Context::default(), network(20_000), [true; 3], false);
        job.stop();
        assert_eq!(wait(&job).len(), 20_000);
        assert!(job.progress() < 1.0);
    }

    #[test]
    fn jobs_report_results_and_crashes() {
        let ctx = egui::Context::default();
        let finish = |job: Job<i32>| {
            loop {
                if let Some(result) = job.poll() {
                    return result;
                }
                std::thread::yield_now();
            }
        };
        assert_eq!(finish(Job::start(&ctx, || Ok(5))), Ok(5));
        assert!(finish(Job::start(&ctx, || panic!("on purpose"))).is_err());
    }
}
