//! Integration tests for local persistence, the original ScratchJr JSON
//! format and `.sjr` archive import/export.

use scratchjr_rust::blocks::{Arg, Block, BlockKind};
use scratchjr_rust::model::Project;
use scratchjr_rust::storage::{AppStore, MEDIA_CATEGORIES};
use serde_json::json;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn temp_store() -> AppStore {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "scratchjr-rust-it-{}-{}-{}",
        std::process::id(),
        nonce,
        n
    ));
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    AppStore::at(root, assets)
}

fn build_rich_project() -> Project {
    let mut p = Project::new("Rich Project");
    let tic = p.page().sprites[0].id.clone();
    {
        let s = p.page_mut().sprite_mut(&tic).unwrap();
        s.x = 120.0;
        s.y = 90.0;
        s.home_x = 120.0;
        s.home_y = 90.0;
        s.angle = 30.0;
        s.scale = 0.75;
        s.flip = true;
        let mut rep = Block::with_arg(BlockKind::Repeat, Arg::Num(4.0));
        rep.inside
            .push(Block::with_arg(BlockKind::Forward, Arg::Num(2.0)));
        rep.inside
            .push(Block::with_arg(BlockKind::Grow, Arg::Num(1.0)));
        rep.dx = 80.0;
        rep.dy = 20.0;
        s.scripts.push(vec![
            Block::new(BlockKind::OnFlag),
            rep,
            Block::with_arg(BlockKind::Say, Arg::Str("hello world".into())),
            Block::with_arg(BlockKind::GotoPage, Arg::Str("2".into())),
        ]);
    }
    p.add_page_after_current();
    p.data.pages[1].background = Some("Farm.svg".into());
    let cat = p.data.pages[1].add_character("Orange.svg", "Cat", 163.0, 185.0);
    p.data.pages[1].sprite_mut(&cat).unwrap().scripts.push(vec![
        Block::with_arg(BlockKind::OnMessage, Arg::Str("Blue".into())),
        Block::with_arg(BlockKind::Message, Arg::Str("Red".into())),
    ]);
    p.data.pages[1].add_text();
    // Storage refreshes this metadata on save; mirror that for a standalone
    // wrapper roundtrip.
    p.meta.thumbnail.as_mut().unwrap().pagecount = 2;
    p
}

#[test]
fn original_metadata_wrapper_roundtrips_nested_scripts_and_pages() {
    let p = build_rich_project();
    let wrapper = p.to_wrapper_json();
    assert_eq!(wrapper["name"], "Rich Project");
    assert_eq!(wrapper["version"], "iOSv01");
    assert_eq!(wrapper["deleted"], "NO");
    assert_eq!(wrapper["thumbnail"]["pagecount"], 2);
    assert!(
        wrapper["json"].is_object(),
        ".sjr data.json embeds the parsed project object"
    );

    let parsed = Project::from_wrapper(&wrapper).unwrap();
    assert_eq!(parsed.to_wrapper_json(), wrapper);
    assert_eq!(parsed.meta.name, "Rich Project");
    assert_eq!(parsed.meta.thumbnail.as_ref().unwrap().pagecount, 2);
    assert_eq!(parsed.data.pages.len(), 2);
    assert_eq!(parsed.data.pages[1].sprites.len(), 3);
    assert_eq!(parsed.page().background.as_deref(), Some("Farm.svg"));
    let scripts = &parsed.data.pages[0].sprites[0].scripts;
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].len(), 4);
    assert_eq!(scripts[0][1].inside.len(), 2);
}

#[test]
fn page_add_switch_delete_and_duplicate_keep_consistent_state() {
    let mut p = build_rich_project();
    assert_eq!(p.data.pages.len(), 2);
    assert_eq!(p.data.pages[0].num, 1);
    assert_eq!(p.data.pages[1].num, 2);
    assert_eq!(p.data.current_page, "page 2");
    assert!(p.data.switch_page(0));
    assert_eq!(p.data.current_page, "page 1");
    assert!(!p.data.switch_page(99));

    let dup = p.duplicate_as("Copy");
    assert_eq!(dup.meta.name, "Copy");
    assert_eq!(dup.data, p.data);

    assert!(p.delete_page(1));
    assert_eq!(p.data.pages.len(), 1);
    // Official fallback: deleting the only remaining page resets to a fresh
    // blank page rather than refusing the operation.
    assert!(p.delete_page(0));
    assert_eq!(p.data.pages.len(), 1);
    assert_eq!(p.data.pages[0].num, 1);
    assert!(!p.data.pages[0].sprites.is_empty(), "fresh page keeps default mascot");
    p.renumber_pages();
    assert_eq!(p.data.pages[0].num, 1);
}

#[test]
fn save_edit_reload_and_project_media_lifecycle() {
    let store = temp_store();
    let (id, mut p) = store.create_project("Persisted").unwrap();
    let sid = p.page().sprites[0].id.clone();
    p.page_mut().sprite_mut(&sid).unwrap().scripts.push(vec![
        Block::new(BlockKind::OnFlag),
        Block::with_arg(BlockKind::Forward, Arg::Num(3.0)),
    ]);

    // User-created media stored inside the project directory.
    store
        .store_media(&id, "characters", "custom_cat.png", b"\x89PNG\r\n\x1a\n")
        .unwrap();
    store
        .store_media(&id, "backgrounds", "custom_bg.png", b"BG")
        .unwrap();
    store
        .store_media(&id, "sounds", "rec_test.wav", b"RIFFxxxxWAVE")
        .unwrap();
    p.page_mut().background = Some("custom_bg.png".into());
    let custom = p
        .page_mut()
        .add_character("custom_cat.png", "Custom", 100.0, 100.0);
    p.page_mut()
        .sprite_mut(&custom)
        .unwrap()
        .sounds
        .push("rec_test.wav".into());

    store.save_project(&id, &mut p).unwrap();
    let loaded = store.load_project(&id).unwrap();
    assert_eq!(loaded, p);

    let list = store.list_projects().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].page_count, 1);
    assert_eq!(list[0].name, "Persisted");

    // Metadata-only rename must preserve project content.
    store.rename_project(&id, "Persisted Renamed").unwrap();
    let renamed = store.load_project(&id).unwrap();
    assert_eq!(renamed.meta.name, "Persisted Renamed");
    assert_eq!(renamed.data, p.data);

    let (copy_id, copy) = store.duplicate_project(&id).unwrap();
    assert_eq!(copy.meta.name, "Persisted Renamed copy");
    assert_eq!(copy.data, p.data);
    let copy_sound = store
        .project_media_path(&copy_id, "sounds", "rec_test.wav")
        .unwrap();
    assert!(copy_sound.is_file(), "project media must be duplicated");

    store.delete_project(&copy_id).unwrap();
    assert!(!store.project_dir(&copy_id).exists());
    let _ = fs::remove_dir_all(store.root());
}

#[test]
fn sjr_export_import_preserves_data_and_custom_media() {
    let store = temp_store();
    let (id, mut p) = store.create_project("SJR Roundtrip").unwrap();
    store
        .store_media(&id, "characters", "custom_me.png", b"PNGDATA")
        .unwrap();
    store
        .store_media(&id, "backgrounds", "my_bg.png", b"BGDATA")
        .unwrap();
    store
        .store_media(&id, "sounds", "rec_1.wav", b"WAVDATA")
        .unwrap();
    p.page_mut().background = Some("my_bg.png".into());
    let custom = p
        .page_mut()
        .add_character("custom_me.png", "Me", 120.0, 160.0);
    {
        let s = p.page_mut().sprite_mut(&custom).unwrap();
        s.sounds.push("rec_1.wav".into());
        s.scripts.push(vec![
            Block::new(BlockKind::OnFlag),
            Block::with_arg(BlockKind::PlayUserSnd, Arg::Str("1".into())),
        ]);
    }
    p.add_page_after_current();
    p.data.pages[1].background = Some("Farm.svg".into());
    store.save_project(&id, &mut p).unwrap();

    let (bytes, report) = store.export_sjr_bytes(&id).unwrap();
    assert_eq!(
        report.assets, 7,
        "library + custom media + generated thumbnail must be packed"
    );
    assert!(report.missing.is_empty(), "missing: {:?}", report.missing);
    assert_eq!(report.bytes, bytes.len());
    assert_eq!(&bytes[..2], b"PK");

    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut names: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().to_string())
        .collect();
    names.sort();
    for expected in [
        "project/data.json",
        "project/backgrounds/my_bg.png",
        "project/characters/custom_me.png",
        "project/sounds/rec_1.wav",
    ] {
        assert!(
            names.contains(&expected.to_string()),
            "missing zip entry {expected}: {names:?}"
        );
    }
    let mut data_json = String::new();
    zip.by_name("project/data.json")
        .unwrap()
        .read_to_string(&mut data_json)
        .unwrap();
    let wrapper: serde_json::Value = serde_json::from_str(&data_json).unwrap();
    assert_eq!(wrapper["name"], "SJR Roundtrip");
    assert_eq!(wrapper["thumbnail"]["pagecount"], 2);

    // Export to a real file and import into a completely separate store.
    let file = store.root().join("roundtrip.sjr");
    let file_report = store.export_sjr_file(&id, &file).unwrap();
    assert_eq!(file_report.bytes, bytes.len());
    let other = temp_store();
    let (new_id, imported) = other.import_file(&file).unwrap();
    assert!(!new_id.is_empty());
    assert_eq!(other.list_projects().unwrap().len(), 1);
    assert_eq!(imported.meta.name, "SJR Roundtrip");
    assert_eq!(imported.data.to_json(), p.data.to_json());
    assert_eq!(
        other
            .read_project_media(&new_id, "custom_me.png")
            .unwrap()
            .1,
        b"PNGDATA"
    );
    assert_eq!(
        other.read_project_media(&new_id, "my_bg.png").unwrap().1,
        b"BGDATA"
    );
    assert_eq!(
        other.read_project_media(&new_id, "rec_1.wav").unwrap().1,
        b"WAVDATA"
    );
    // Every category is valid and the imported project can be loaded again.
    for cat in MEDIA_CATEGORIES {
        assert!(!cat.is_empty());
    }
    let reloaded = other.load_project(&new_id).unwrap();
    assert_eq!(reloaded.data, imported.data);

    let _ = fs::remove_dir_all(store.root());
    let _ = fs::remove_dir_all(other.root());
}

#[test]
fn import_accepts_bare_wrapper_json_and_rejects_corrupt_data() {
    let store = temp_store();
    let source = build_rich_project();
    let bare = source.to_data_json();
    let wrapper = json!({
        "name": "Bare Import",
        "version": "iOSv01",
        "deleted": "NO",
        "json": serde_json::to_string(&bare).unwrap()
    });
    let bytes = serde_json::to_vec(&wrapper).unwrap();
    let (id, imported) = store.import_bytes(&bytes).unwrap();
    assert_eq!(imported.meta.name, "Bare Import");
    assert_eq!(imported.data.to_json(), source.data.to_json());
    let reloaded = store.load_project(&id).unwrap();
    assert_eq!(reloaded.data.to_json(), imported.data.to_json());
    assert_eq!(reloaded.data.to_json(), source.data.to_json());

    assert!(store.import_bytes(b"not json").is_err());
    assert!(store.import_bytes(b"PK\x03\x04broken").is_err());
    let _ = fs::remove_dir_all(store.root());
}
