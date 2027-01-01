//! Run-local visual evidence. Call the identity and scene hooks before projecting a snapshot.
mod identity;
pub(crate) use identity::sync_aptitudes;

use uma_brain::{Aptitude, ObservedAptitudes};
use uma_core::{
    AptitudeProvenance, AptitudeRevision, CommitSeq, InstanceId, ObservedFullAptitudes, RunId,
    SceneId, SnapshotIdentity,
};

// First half of April in years two and three (L'Arc model turns 30 and 54).
pub(crate) const INHERITANCE_TURNS: [u16; 2] = [31, 55];

#[derive(Debug)]
struct Observation {
    instance_id: InstanceId,
    trainee_id: Option<u32>,
    commit_seq: CommitSeq,
    revision: AptitudeRevision,
}

#[derive(Debug, Default)]
pub struct AptitudeTracker {
    sequence: u64,
    observation: Option<Observation>,
}

impl AptitudeTracker {
    /// Includes stale evidence for diagnostics. Use the projections for planning.
    pub fn current(&self) -> Option<&AptitudeRevision> {
        self.observation.as_ref().map(|o| &o.revision)
    }

    /// The visual snapshot that supplied this grid, even across later same-run commits.
    pub fn observed_commit_seq(&self) -> Option<CommitSeq> {
        self.observation.as_ref().map(|o| o.commit_seq)
    }

    /// Replace the entire observation. A partial refresh cannot inherit older cells, and a page
    /// that fades with fewer cells takes nothing away while no inheritance lies between.
    /// Use the prep snapshot's turn (0 before the first playable turn) for a passive seed.
    pub fn record_visual(
        &mut self,
        identity: &SnapshotIdentity,
        turn: u16,
        trainee_id: Option<u32>,
        provenance: AptitudeProvenance,
        mut grades: ObservedFullAptitudes,
    ) -> Option<&AptitudeRevision> {
        for grade in grades
            .surface
            .iter_mut()
            .chain(&mut grades.distance)
            .chain(&mut grades.strategy)
        {
            *grade = grade.filter(|g| Aptitude::from_u8(*g).is_some());
        }
        let same = |o: &&Observation| o.trainee_id == trainee_id && o.revision.run_id == identity.run_id;
        if let Some(known) = self.observation.as_ref().filter(same).map(|o| &o.revision)
            && !known.stale && read_cells(&known.grades) > read_cells(&grades)
        {
            return self.current();
        }
        if !matches!(
            provenance,
            AptitudeProvenance::VisualStatusPanel | AptitudeProvenance::VisualPrepConfirm
        ) || grades == ObservedFullAptitudes::default()
        {
            self.observation = None;
            return None;
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("aptitude sequence exhausted");
        self.observation = Some(Observation {
            instance_id: identity.instance_id.clone(),
            trainee_id,
            commit_seq: identity.commit_seq,
            revision: AptitudeRevision {
                run_id: identity.run_id.clone(),
                epoch: identity.source_epoch,
                turn,
                revision: self.sequence,
                provenance,
                grades,
                stale: false,
            },
        });
        self.current()
    }

    /// Compare to the actual reading so skipped frames still cross both boundaries,
    /// and a fresh read on the boundary turn remains valid. The page can be seen before the
    /// date changes. On every other turn there is no inheritance, whatever a page looks like.
    pub fn note_scene(&mut self, scene: SceneId, turn: Option<u16>) {
        if let Some(o) = &mut self.observation {
            let r = &mut o.revision;
            let due = turn.is_none_or(|now| INHERITANCE_TURNS.iter().any(|&t| now == t || now + 1 == t));
            r.stale |= scene == SceneId::Inheritance && due
                || turn
                    .is_some_and(|now| INHERITANCE_TURNS.iter().any(|&t| r.turn < t && t <= now));
        }
    }

    /// Unknown trainee identity is its own binding. Never reuse it after identification.
    /// Set `untrusted_handoff` on reattachment or a lease handoff without continuity.
    pub fn invalidate_on_run_or_handoff(
        &mut self,
        identity: &SnapshotIdentity,
        trainee_id: Option<u32>,
        untrusted_handoff: bool,
    ) {
        if untrusted_handoff
            || self.observation.as_ref().is_some_and(|o| {
                o.instance_id != identity.instance_id
                    || o.revision.run_id != identity.run_id
                    || o.revision.epoch != identity.source_epoch
                    || o.trainee_id != trainee_id
            })
        {
            self.observation = None;
        }
    }

    pub fn clear_on_handoff(&mut self) {
        self.observation = None;
    }

    fn fresh(&self) -> Option<&AptitudeRevision> {
        self.current().filter(|r| !r.stale)
    }

    /// Race dates depend on the course. Running style is chosen separately.
    pub(crate) fn course_grades_complete(&self, id: &SnapshotIdentity) -> bool {
        self.fresh().is_some_and(|r| {
            r.run_id == id.run_id && r.epoch == id.source_epoch
                && !r.grades.surface.contains(&None) && !r.grades.distance.contains(&None)
        })
    }

    /// Her grades as they were read last. An inheritance only raises them, so what suited her
    /// then still does.
    pub(crate) fn last_read(&self, surface: Option<uma_core::RaceSurface>, meters: Option<u32>) -> ObservedAptitudes {
        self.current().map(|r| course_cells(&r.grades, surface, meters)).unwrap_or_default()
    }

    pub fn project(
        &self,
        surface: Option<uma_core::RaceSurface>,
        meters: Option<u32>,
    ) -> (ObservedAptitudes, AptitudeProvenance, Option<u64>) {
        let Some(r) = self.fresh() else {
            return Default::default();
        };
        let observed = course_cells(&r.grades, surface, meters);
        if observed == ObservedAptitudes::default() {
            return Default::default();
        }
        (observed, r.provenance, Some(r.revision))
    }

    pub fn project_style_aptitudes(&self) -> Option<[u8; 4]> {
        let [front, pace, late, end] = self.fresh()?.grades.strategy;
        Some([front?, pace?, late?, end?])
    }
}

fn read_cells(g: &ObservedFullAptitudes) -> usize {
    g.surface.iter().chain(&g.distance).chain(&g.strategy).flatten().count()
}

fn course_cells(
    g: &ObservedFullAptitudes, surface: Option<uma_core::RaceSurface>, meters: Option<u32>,
) -> ObservedAptitudes {
    let surface = match surface {
        Some(uma_core::RaceSurface::Turf) => g.surface[0],
        Some(uma_core::RaceSurface::Dirt) => g.surface[1],
        None => None,
    };
    ObservedAptitudes {
        surface: surface.and_then(Aptitude::from_u8),
        distance: match meters {
            Some(1..=1400) => g.distance[0],
            Some(1401..=1800) => g.distance[1],
            Some(1801..=2400) => g.distance[2],
            Some(2401..) => g.distance[3],
            Some(0) | None => None,
        }.and_then(Aptitude::from_u8),
        strategy: None,
    }
}

/// One monotonic visit cursor per active run. Claim before opening the modal.
/// Neither a failed read nor a close releases the visit. Advance the sequence
/// only on a genuine new visit, never on the modal round trip.
#[derive(Debug, Default)]
pub struct AptitudePeekGate {
    last: Option<(RunId, u16, u64)>,
}

impl AptitudePeekGate {
    pub fn try_begin(&mut self, run_id: &str, turn: u16, visit_seq: u64) -> bool {
        if let Some((run, t, seq)) = &self.last
            && run == run_id
            && (turn, visit_seq) <= (*t, *seq)
        {
            return false;
        }
        self.last = Some((run_id.to_owned(), turn, visit_seq));
        true
    }
}

#[test]
fn surface_aliases_project_only_the_observed_cell() {
    let mut tracker = AptitudeTracker::default();
    let game = crate::runtime_tests::proposal("surfaces");
    let snapshot = crate::StateCommitter::new("test", game.source).commit(game).unwrap();
    tracker.record_visual(
        &snapshot.identity, snapshot.turn, None, AptitudeProvenance::VisualStatusPanel,
        ObservedFullAptitudes { surface: [Some(7), Some(1)], ..Default::default() },
    );
    for (surface, expected) in [(uma_core::RaceSurface::Turf, 7), (uma_core::RaceSurface::Dirt, 1)] {
        assert_eq!(tracker.project(Some(surface), None).0.surface.map(|v| v as u8), Some(expected));

    }
}
