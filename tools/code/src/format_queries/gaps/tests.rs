use super::spells;

#[test]
fn a_region_spells_a_name_in_any_case() {
    assert!(spells("see ZZ_Dead.go", "zz_dead"));
    assert!(!spells("Code Belt &amp; design &lt;MIT&gt;", "zz_dead"));
}

#[test]
fn a_region_with_an_escape_may_spell_any_name() {
    assert!(spells("<a href=\"&#122;z_dead.go\">", "zz_dead"));
    assert!(spells("<a href=\"zz&lowbar;dead.go\">", "zz_dead"));
    assert!(spells("[dead](%7Az_dead.go)", "zz_dead"));
    assert!(!spells("width: 100%; margin: 5% auto", "zz_dead"));
    assert!(!spells(
        "<title>{{ .Title }} &middot; Go CDK &copy; 2019</title>",
        "zz_dead"
    ));
}
