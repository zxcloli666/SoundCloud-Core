use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tokio::task::AbortHandle;
use ts_rs::TS;

use crate::library::{Library, lock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchBox {
    Search,
    Discover,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Typed {
    pub text: String,
    pub settled: String,
}

#[derive(Default)]
pub(crate) struct Typing {
    pub search: Typed,
    pub discover: Typed,
    timers: HashMap<SearchBox, (u64, AbortHandle)>,
    tickets: u64,
}

impl Typing {
    fn typed(&mut self, field: SearchBox) -> &mut Typed {
        match field {
            SearchBox::Search => &mut self.search,
            SearchBox::Discover => &mut self.discover,
        }
    }
}

impl Library {
    pub fn type_query(&self, field: SearchBox, text: &str, now: bool) {
        let wait = match field {
            SearchBox::Search => self.0.timing.search_debounce,
            SearchBox::Discover => self.0.timing.discover_debounce,
        };
        {
            let mut typing = lock(&self.0.typing);
            if let Some((_, timer)) = typing.timers.remove(&field) {
                timer.abort();
            }
            let typed = typing.typed(field);
            typed.text = text.to_string();
            let settled = typed.settled == text.trim();
            if !now && !settled {
                typing.tickets += 1;
                let ticket = typing.tickets;
                let timer = self.later(wait, move |library| {
                    library.settle_query(field, Some(ticket))
                });
                typing.timers.insert(field, (ticket, timer));
            }
        }
        if now {
            self.settle_query(field, None);
        } else {
            self.publish_search();
        }
    }

    fn settle_query(&self, field: SearchBox, ticket: Option<u64>) {
        {
            let mut typing = lock(&self.0.typing);
            let current = typing.timers.get(&field).map(|(due, _)| *due);
            if ticket.is_some() && ticket != current {
                return;
            }
            typing.timers.remove(&field);
            let typed = typing.typed(field);
            typed.settled = typed.text.trim().to_string();
        }
        self.publish_search();
    }
}
