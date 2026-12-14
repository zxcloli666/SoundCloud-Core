use crate::model::{RecapActKind, RecapData};

pub fn build_acts(data: &RecapData) -> Vec<RecapActKind> {
    if !data.ready {
        return Vec::new();
    }

    let mut acts = vec![RecapActKind::Opening, RecapActKind::TimeAndScale];

    if !data.top_artists.is_empty() {
        if data
            .quiz
            .as_ref()
            .is_some_and(|q| q.top_artist_choices.len() >= 2)
        {
            acts.push(RecapActKind::QuizArtist);
        }
        acts.push(RecapActKind::TopArtist);
        if data.top_artists.len() >= 2 {
            acts.push(RecapActKind::TopArtists);
        }
    }

    if !data.top_tracks.is_empty() {
        if data
            .quiz
            .as_ref()
            .is_some_and(|q| q.top_track_choices.len() >= 2)
        {
            acts.push(RecapActKind::QuizTrack);
        }
        acts.push(RecapActKind::TopTrack);
        if data.top_tracks.len() >= 2 {
            acts.push(RecapActKind::TopTracks);
        }
    }

    if data.insights.drop_trap.is_some()
        || data.insights.repeat_streak.is_some()
        || data.insights.desktop_crown.is_some()
        || data.insights.superlike_anthem.is_some()
        || data.insights.love_at_first_play.is_some()
        || data.insights.untouchable_track.is_some()
    {
        acts.push(RecapActKind::SignatureMoment);
    }

    if data
        .insights
        .contrast_3am_vs_day
        .as_ref()
        .is_some_and(|c| c.night_track.is_some() || c.day_track.is_some())
    {
        acts.push(RecapActKind::NightVsDay);
    }

    if data.sound_twin.is_some() {
        acts.push(RecapActKind::SoundTwin);
    }

    if data.insights.time_machine.is_some()
        || data
            .insights
            .underground
            .as_ref()
            .and_then(|u| u.rarest_gem.as_ref())
            .is_some()
    {
        acts.push(RecapActKind::TasteCoords);
    }

    acts.push(RecapActKind::ArchetypeFinale);
    acts
}
