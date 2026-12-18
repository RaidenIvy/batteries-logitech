//! Metadata for asynchronous observations, separate from device readings.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Outcome {
    #[default]
    Awaiting,
    Complete,
    Partial,
    Failed,
}

pub(crate) struct Observation<T> {
    pub readings: T,
    pub complete: bool,
    pub persisted: bool,
    pub observed_seconds: u64,
}

#[derive(Default)]
pub(crate) struct ProbeStatus {
    outcome: Outcome,
    last_observation: Option<u64>,
    persisted: bool,
}
impl ProbeStatus {
    pub fn observe<T>(&mut self, item: &Observation<T>) {
        self.outcome = if item.complete {
            Outcome::Complete
        } else {
            Outcome::Partial
        };
        self.last_observation = Some(item.observed_seconds);
        self.persisted = item.persisted;
    }
    pub fn fail(&mut self) {
        self.outcome = Outcome::Failed;
    }
    pub fn complete(&self) -> bool {
        self.outcome == Outcome::Complete
    }
    pub fn awaiting(&self) -> bool {
        self.outcome == Outcome::Awaiting
    }
    pub fn caption(&self, now: u64) -> String {
        let state = match self.outcome {
            Outcome::Awaiting => "Aucun relevé pour l'instant",
            Outcome::Complete => "Inventaire lu",
            Outcome::Partial => "Inventaire incomplet — appareils manquants possibles",
            Outcome::Failed => "Lecture interrompue — dernier relevé conservé s'il existe",
        };
        let age = match self.last_observation.and_then(|at| now.checked_sub(at)) {
            Some(s) if s < 60 => format!(" · dernier relevé il y a {s} s"),
            Some(s) if s < 3600 => format!(" · dernier relevé il y a {} min", s / 60),
            Some(s) => format!(" · dernier relevé il y a {} h", s / 3600),
            None if self.last_observation.is_some() => " · horloge modifiée".into(),
            None => String::new(),
        };
        let storage = if self.last_observation.is_some() && !self.persisted {
            " · cache non enregistré"
        } else {
            ""
        };
        format!("{state}{age}{storage}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_never_invents_a_measurement_or_turns_a_cached_value_into_a_new_one() {
        let mut status = ProbeStatus::default();
        status.fail();
        assert!(!status.complete());
        assert!(!status.caption(100).contains("100 s"));
        status.observe(&Observation {
            readings: 42,
            complete: true,
            persisted: true,
            observed_seconds: 102,
        });
        assert!(status.complete());
        status.fail();
        assert!(!status.complete());
        assert!(status.caption(116).contains("14 s"));
        assert!(status.caption(116).contains("interrompue"));
        status.observe(&Observation {
            readings: (),
            complete: true,
            persisted: true,
            observed_seconds: 117,
        });
        assert!(status.complete());
        assert!(status.caption(118).contains("1 s"));
    }

    #[test]
    fn partial_and_cache_error_are_distinct_from_failed_measurement() {
        let mut status = ProbeStatus::default();
        status.observe(&Observation {
            readings: (),
            complete: false,
            persisted: false,
            observed_seconds: 7,
        });
        assert!(!status.complete());
        assert!(status.caption(8).contains("incomplet"));
        assert!(status.caption(8).contains("cache non enregistré"));
        assert!(!status.caption(8).contains("interrompue"));
        assert!(status.caption(6).contains("horloge modifiée"));
    }
}
