use akash_figures::Written;
use akash_proto::Unit;

fn money(code: &str) -> Unit {
    Unit::Currency { code: code.into() }
}

#[test]
fn every_unit_is_written_in_full_and_in_short() {
    let stars = Unit::Rating { out_of: 5 };
    let cases = [
        (Unit::Count, 0.0, "0", "0"),
        (Unit::Count, 1284.0, "1,284", "1.3k"),
        (Unit::Count, 26.5, "26.5", "26.5"),
        (Unit::Count, 1_126_000.0, "1,126,000", "1.1M"),
        (Unit::Percent, 3.13, "3.1%", "3.1%"),
        (Unit::Percent, 42.0, "42.0%", "42%"),
        (money("USD"), 308_160.0, "$308,160", "$308k"),
        (money("USD"), 12.5, "$12.50", "$12.50"),
        (money("USD"), 1234.56, "$1,235", "$1.2k"),
        (money("EUR"), 40.0, "€40", "€40"),
        (money("JPY"), 1980.0, "¥1,980", "¥2k"),
        (money("SEK"), 1200.0, "1,200 SEK", "1.2k SEK"),
        (Unit::Hours, 7.0 + 10.0 / 60.0, "7 h 10 min", "7.2 h"),
        (Unit::Hours, 8.0, "8 h", "8 h"),
        (Unit::Hours, 0.4, "24 min", "24 min"),
        (Unit::Hours, 1234.0, "1,234 h", "1.2k h"),
        (Unit::Minutes, 24.0, "24 min", "24 min"),
        (stars.clone(), 4.796, "4.8/5", "4.8"),
        (stars, 5.0, "5.0/5", "5.0"),
    ];
    for (unit, value, full, short) in cases {
        assert_eq!(Written::full(value, &unit).to_string(), full);
        assert_eq!(Written::short(value, &unit).to_string(), short);
    }
}

#[test]
fn a_minus_stands_before_the_symbol_and_never_before_nothing() {
    let dollars = money("USD");
    let full = |value, unit: &Unit| Written::full(value, unit).to_string();
    assert_eq!(full(-1250.0, &dollars), "\u{2212}$1,250");
    assert_eq!(full(-0.5, &Unit::Hours), "\u{2212}30 min");
    assert_eq!(full(-0.0, &Unit::Count), "0");
    assert_eq!(full(-0.0, &Unit::Percent), "0.0%");
}

#[test]
fn rounding_never_leaves_a_number_in_the_size_below() {
    let short = |value, unit: &Unit| Written::short(value, unit).to_string();
    assert_eq!(short(999.6, &Unit::Count), "1k");
    assert_eq!(short(9_960.0, &Unit::Count), "10k");
    assert_eq!(short(999_600.0, &Unit::Count), "1M");
    assert_eq!(Written::full(99.96, &Unit::Percent).to_string(), "100%");
    assert_eq!(Written::full(7.9999, &Unit::Hours).to_string(), "8 h");
    assert_eq!(Written::full(0.9999, &Unit::Hours).to_string(), "1 h");
}

#[test]
fn something_small_is_not_written_as_nothing() {
    assert_eq!(Written::full(0.0043, &Unit::Percent).to_string(), "0.0043%");
    assert_eq!(Written::full(0.001, &money("USD")).to_string(), "$0.001");
    assert_eq!(Written::full(0.005, &Unit::Hours).to_string(), "0.3 min");
    assert_eq!(Written::full(5e-300, &Unit::Count).to_string(), "5.0e-300");
    assert_eq!(Written::full(2e18, &Unit::Count).to_string(), "2.0e18");
}
