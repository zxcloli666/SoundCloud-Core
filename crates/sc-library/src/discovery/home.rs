use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::library::{Library, lock};
use crate::pages::ClusterId;

pub const HOME_KEY: &str = "library.home";
pub(crate) const DOC_NAME: &str = "home";
pub(crate) const DOC_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct HomeDoc {
    pub station: ClusterId,
}

impl Default for HomeDoc {
    fn default() -> Self {
        Self {
            station: ClusterId::Wave,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct HomeState {
    pub station: ClusterId,
    pub active: ClusterId,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            station: ClusterId::Wave,
            active: ClusterId::Wave,
        }
    }
}

#[derive(Default)]
pub(crate) struct Stations {
    pub shown: Vec<ClusterId>,
    pub loaded: bool,
}

impl Library {
    pub fn pick_station(&self, station: ClusterId) {
        self.0.home.update(|doc| doc.station = station);
        self.publish_home();
    }

    pub(crate) fn home_stations(&self, shown: Vec<ClusterId>, loaded: bool) {
        *lock(&self.0.stations) = Stations { shown, loaded };
        self.publish_home();
    }

    pub(crate) fn publish_home(&self) {
        let station = self.0.home.read(|doc| doc.station);
        let active = {
            let stations = lock(&self.0.stations);
            let offered = stations.shown.contains(&station)
                || (!stations.loaded && station != ClusterId::Discover);
            if offered { station } else { ClusterId::Wave }
        };
        let state = HomeState { station, active };
        if self.0.home_state.read(|known| *known != state) {
            self.0.home_state.set(state);
        }
    }
}
