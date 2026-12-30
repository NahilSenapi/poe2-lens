//! Prices of the whole currency exchange, for the dashboard's Market page.
use crate::trade::{PRICE_LIFETIME, Quote};
use std::{cmp::Ordering, collections::HashMap, time::Instant};

/// In divine orbs. One odd sale moves the price of what trades for less.
const MIN_TRADED: f64 = 100.0;
const MOVERS: usize = 5;

#[derive(Default)]
pub struct Market {
    pub league: String,
    pub prices: HashMap<String, Quote>,
    /// Addresses of the items' pictures, by name.
    pub pictures: HashMap<String, String>,
    pub loaded: Option<Instant>,
    /// Waiting for prices.
    pub asked: bool,
    /// Why loading failed. Nothing is loaded again until the user says so.
    pub error: Option<String>,
    pub search: String,
    /// The chosen category's shown name. Empty for the overview.
    pub category: &'static str,
}

pub type Entry<'a> = (&'a str, Quote);

impl Market {
    pub fn is_stale(&self) -> bool {
        !self.asked
            && self.error.is_none()
            && self.loaded.is_none_or(|at| at.elapsed() >= PRICE_LIFETIME)
    }

    fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.prices.iter().map(|(name, quote)| (name.as_str(), *quote))
    }

    /// Items of the chosen category whose name contains the search text, most valuable first.
    pub fn found(&self) -> Vec<Entry<'_>> {
        let text = self.search.trim().to_lowercase();
        let mut found: Vec<_> = self
            .entries()
            .filter(|(_, quote)| self.category.is_empty() || quote.category == self.category)
            .filter(|(name, _)| name.to_lowercase().contains(&text))
            .collect();
        found.sort_by(|a, b| by(b.1.price.divine, a.1.price.divine, a, b));
        found
    }

    /// What rose and what fell most in 7 days.
    pub fn movers(&self) -> [Vec<Entry<'_>>; 2] {
        [1.0, -1.0].map(|direction| {
            let change = |entry: &Entry| entry.1.trend().unwrap_or(0.0) * direction;
            let mut movers: Vec<_> = self
                .entries()
                .filter(|entry| entry.1.traded >= MIN_TRADED && change(entry) > 0.0)
                .collect();
            movers.sort_by(|a, b| by(change(b), change(a), a, b));
            movers.truncate(MOVERS);
            movers
        })
    }
}

/// Equal values go by name, or their order would change with each load.
fn by(first: f64, second: f64, a: &Entry, b: &Entry) -> Ordering {
    first.total_cmp(&second).then_with(|| a.0.cmp(b.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trade::ExchangePrice;

    fn market(items: &[(&str, f64, Option<f64>, f64)]) -> Market {
        let prices = items.iter().map(|&(name, divine, trend, traded)| {
            let price = ExchangePrice { divine, exalted: divine * 400.0 };
            let history = trend.map(|trend| [trend; 7]);
            let category = if name.starts_with("Omen") { "Ritual" } else { "Currency" };
            (name.to_owned(), Quote { price, history, traded, category })
        });
        Market { prices: prices.collect(), ..Market::default() }
    }

    fn names<'a>(entries: &[Entry<'a>]) -> Vec<&'a str> {
        entries.iter().map(|entry| entry.0).collect()
    }

    #[test]
    fn lists_what_rose_and_fell() {
        let market = market(&[
            ("Up 1", 1.0, Some(1.0), 100.0),
            ("Up 2", 1.0, Some(2.0), 500.0),
            ("Up 3", 1.0, Some(3.0), 500.0),
            ("Up 4", 1.0, Some(4.0), 500.0),
            ("Up 5b", 1.0, Some(5.0), 500.0),
            ("Up 5a", 1.0, Some(5.0), 500.0),
            ("Down", 1.0, Some(-60.0), 500.0),
            ("Down more", 1.0, Some(-70.0), 500.0),
            ("Hardly traded", 1.0, Some(275.0), 99.0),
            ("Steady", 1.0, Some(0.0), 500.0),
            ("Divine Orb", 1.0, None, 500.0),
        ]);
        let [up, down] = market.movers();
        assert_eq!(names(&up), ["Up 5a", "Up 5b", "Up 4", "Up 3", "Up 2"]);
        assert_eq!(names(&down), ["Down more", "Down"]);
    }

    #[test]
    fn finds_items_by_part_of_the_name() {
        let mut market = market(&[
            ("Omen of Light", 23.0, None, 0.0),
            ("Omen of the Hunt", 60.0, None, 0.0),
            ("Mirror of Kalandra", 3664.0, None, 0.0),
        ]);
        market.search = " oMEN ".to_owned();
        assert_eq!(names(&market.found()), ["Omen of the Hunt", "Omen of Light"]);
        market.category = "Currency";
        assert!(market.found().is_empty());
        market.search.clear();
        assert_eq!(names(&market.found()), ["Mirror of Kalandra"]);
        market.category = "Ritual";
        assert_eq!(names(&market.found()), ["Omen of the Hunt", "Omen of Light"]);
    }

    #[test]
    fn loads_once_until_told_to_try_again() {
        let mut market = Market::default();
        assert!(market.is_stale());
        market.asked = true;
        assert!(!market.is_stale());
        (market.asked, market.error) = (false, Some("no network".to_owned()));
        assert!(!market.is_stale());
        (market.error, market.loaded) = (None, Some(Instant::now()));
        assert!(!market.is_stale());
    }
}
