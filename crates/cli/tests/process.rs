//! Real disk readback: every file stays byte-identical during preview; stale plans refuse.
use ait_cli::Apply;
use ait_core::Effected;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

fn hashes(root: &Path) -> std::io::Result<BTreeMap<String, u64>> {
    std::fs::read_dir(root)?
        .map(|entry| {
            let entry = entry?;
            let mut hasher = DefaultHasher::new();
            std::fs::read(entry.path())?.hash(&mut hasher);
            Ok((
                entry.file_name().to_string_lossy().into_owned(),
                hasher.finish(),
            ))
        })
        .collect()
}

#[test]
fn preview_preserves_every_file_apply_writes_the_plan_and_stale_input_refuses() {
    let root = std::env::temp_dir().join(format!("host-apply-{}", std::process::id()));
    std::fs::create_dir(&root).expect("unique fixture directory");
    let file = root.join("target");
    std::fs::write(&file, b"before").expect("target");
    std::fs::write(root.join("untouched"), b"kept").expect("unrelated file");
    let before = hashes(&root).expect("hash every file");
    let plan = (b"before".to_vec(), b"after".to_vec());
    let writer = |(old, new): (Vec<u8>, Vec<u8>)| {
        if std::fs::read(&file).expect("current input") != old {
            return Err("plan is stale: target changed");
        }
        std::fs::write(&file, &new).expect("apply");
        Ok(new)
    };
    let preview = Apply::default().effect(plan.clone(), writer);
    assert_eq!(preview, Ok(Effected::Planned { plan: plan.clone() }));
    assert_eq!(hashes(&root).expect("hash every file"), before);
    assert_eq!(
        Apply { apply: true }.effect(plan.clone(), writer),
        Ok(Effected::Applied { done: b"after".to_vec() })
    );
    assert_eq!(std::fs::read(&file).expect("readback"), b"after");
    assert_eq!(
        std::fs::read(root.join("untouched")).expect("readback"),
        b"kept"
    );
    let after = hashes(&root).expect("hash every file");
    assert_eq!(
        Apply { apply: true }.effect(plan, writer),
        Err("plan is stale: target changed")
    );
    assert_eq!(hashes(&root).expect("hash every file"), after);
    std::fs::remove_dir_all(root).expect("fixture cleanup");
}
