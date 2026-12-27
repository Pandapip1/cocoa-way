#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_acquire_point_wins_over_the_implicit_fence() {
        assert_eq!(synchronisation(true, true), Synchronisation::Explicit);
        assert_eq!(synchronisation(true, false), Synchronisation::Explicit);
    }

    #[test]
    fn without_an_acquire_point_the_implicit_fence_is_used_when_the_device_offers_it() {
        assert_eq!(synchronisation(false, true), Synchronisation::Implicit);
    }

    #[test]
    fn without_either_the_commit_is_unsynchronised() {
        assert_eq!(synchronisation(false, false), Synchronisation::Unsynchronised);
    }
}
