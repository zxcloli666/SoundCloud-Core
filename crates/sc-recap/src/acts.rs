use crate::model::{RecapActKind, RecapData};

pub fn build_acts(data: &RecapData) -> Vec<RecapActKind> {
    if !data.ready {
        return Vec::new();
    }

    let mut acts = vec![RecapActKind::Opening, RecapActKind::TimeAndScale];

    if data.insights.drop_trap.is_some() {
        acts.push(RecapActKind::DropTrap);
    }

    if !data.top_artists.is_empty() {
        if data.quiz.is_some() {
            acts.push(RecapActKind::QuizArtist);
        } else {
            acts.push(RecapActKind::TopArtist);
        }
    }

    if !data.top_tracks.is_empty() {
        if data.quiz.is_some() {
            acts.push(RecapActKind::QuizTrack);
        }
        acts.push(RecapActKind::TopTracks);
    }

    if data.insights.desktop_crown.is_some()
        || data.insights.secret_obsession.is_some()
        || data.insights.untouchable_track.is_some()
    {
        acts.push(RecapActKind::CrownAndSecrets);
    }

    if data.insights.contrast_3am_vs_day.is_some() || data.rhythm.kind_share_pct > 0 {
        acts.push(RecapActKind::NightVsDay);
    }

    if data.insights.longest_marathon.is_some()
        || data.insights.binge_day.is_some()
        || data.insights.skip_reflex.is_some()
        || data.insights.love_at_first_play.is_some()
        || data.insights.record_day.is_some()
    {
        acts.push(RecapActKind::Obsessions);
    }

    if data.eras.len() >= 3 {
        acts.push(RecapActKind::ErasAndPivot);
    }

    if !data.sonic.galaxy.is_empty()
        || data.sonic.opposites.is_some()
        || !data.sonic.axes.is_empty()
    {
        acts.push(RecapActKind::SonicGalaxy);
    }

    if data.insights.underground.is_some()
        || data.insights.time_machine.is_some()
        || data.insights.geography.is_some()
    {
        acts.push(RecapActKind::UndergroundAndTime);
    }

    if data.sound_twin.is_some() {
        acts.push(RecapActKind::SoundTwin);
    }

    acts.push(RecapActKind::ArchetypeFinale);
    acts
}
