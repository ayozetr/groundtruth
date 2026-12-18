//! Finding a place to start from: a search box over the map, answered on a thread.

use crate::text::{Lang, lang};
use gt_geo::geocode::Place;
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct Search {
    pub text: String,
    pub results: Vec<Place>,
    pub busy: bool,
    pub error: Option<String>,
    /// The latest search; older answers are dropped.
    ticket: u64,
    tx: Sender<(u64, Result<Vec<Place>, String>)>,
    rx: Receiver<(u64, Result<Vec<Place>, String>)>,
}

impl Default for Search {
    fn default() -> Self {
        let (tx, rx) = channel();
        Search {
            text: String::new(),
            results: Vec::new(),
            busy: false,
            error: None,
            ticket: 0,
            tx,
            rx,
        }
    }
}

impl Search {
    pub fn start(&mut self, ctx: &egui::Context) {
        let query = self.text.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.ticket += 1;
        self.busy = true;
        self.error = None;
        let (ticket, tx, ctx) = (self.ticket, self.tx.clone(), ctx.clone());
        let language = match lang() {
            Lang::Es => "es",
            Lang::En => "en",
        };
        std::thread::spawn(move || {
            let result = gt_geo::http::Client::new(gt_geo::http::Client::default_cache_dir())
                .and_then(|c| gt_geo::geocode::search(&c, &query, language))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send((ticket, result));
            ctx.request_repaint();
        });
    }

    pub fn receive(&mut self) {
        while let Ok((ticket, result)) = self.rx.try_recv() {
            if ticket != self.ticket {
                continue;
            }
            self.busy = false;
            match result {
                Ok(r) => self.results = r,
                Err(e) => self.error = Some(e),
            }
        }
    }

    pub fn clear(&mut self) {
        self.results.clear();
        self.error = None;
    }
}
