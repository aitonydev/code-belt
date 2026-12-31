use super::columns_at;

#[test]
fn the_units_of_a_line_become_bytes_and_columns_in_one_pass() {
    // The emoji is 4 bytes, 2 units and 1 character.
    let line = "a😀bc";
    let columns = columns_at(line, &[0, 1, 3, 5]).expect("every unit is between characters");
    assert_eq!(columns[&0], (0, 1));
    assert_eq!(columns[&1], (1, 2));
    assert_eq!(columns[&3], (5, 3));
    assert_eq!(columns[&5], (7, 5));
    // Unit 2 is inside the emoji, and unit 6 is after the end of the line.
    assert!(columns_at(line, &[2]).is_none());
    assert!(columns_at(line, &[6]).is_none());
}
