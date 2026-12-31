use crate::Chart;

pub fn sample() -> Chart {
    Chart::read(include_str!("sample.toml")).expect("the sample chart is well formed")
}

#[cfg(test)]
mod tests {
    use super::sample;
    use crate::{Chart, Face, Kind};

    #[test]
    fn the_sample_comes_back_as_it_was_written() {
        let chart = sample();
        assert_eq!(Chart::read(&chart.written().unwrap()).unwrap(), chart);
    }

    #[test]
    fn the_sample_holds_a_level_half_seen_six_members_and_five_entries() {
        let chart = sample();
        let first = chart.level(1).unwrap();
        assert!((160..240).contains(&first.squares.len()));
        assert_eq!((chart.party.len(), chart.journal.len()), (6, 5));
        assert_eq!(first.at(0, 0).unwrap().kind, Kind::Start);
        assert!(first.squares.iter().any(|square| square.faces.contains(&Face::Secret)));
        assert!(chart.journal.iter().all(|entry| entry.level == 0 || chart.level(entry.level).unwrap().at(entry.x, entry.y).is_some()));
    }
}
