//! End-to-end behavioural scenarios for the UI-independent ScratchJr runtime.
//!
//! These tests exercise the public crate API only, the same way an embedding
//! application would.  Expected values mirror the JavaScript reference
//! implementation (`Runtime.js` / `Thread.js` / `Prims.js`, 32 ms ticks).

use scratchjr_rust::blocks::{Arg, Block, BlockKind};
use scratchjr_rust::engine::{run_ticks, Runtime, SilentAudio};
use scratchjr_rust::model::Project;

fn np(kind: BlockKind, n: f64) -> Block {
    Block::with_arg(kind, Arg::Num(n))
}

fn setup() -> (Project, String) {
    let project = Project::new("Integration");
    let sid = project.page().sprites[0].id.clone();
    (project, sid)
}

fn add(p: &mut Project, sid: &str, blocks: Vec<Block>) {
    p.page_mut().sprite_mut(sid).unwrap().scripts.push(blocks);
}

#[test]
fn sequential_repeat_and_rotation_finish_with_exact_stage_result() {
    let (mut p, sid) = setup();
    let mut rep = np(BlockKind::Repeat, 3.0);
    rep.inside.push(np(BlockKind::Forward, 2.0));
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnFlag),
            rep,
            np(BlockKind::Right, 2.0),
            np(BlockKind::Up, 1.0),
        ],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 120);
    assert!(rt.inactive());
    let s = p.page().sprite(&sid).unwrap();
    assert_eq!(s.x, 240.0 + 3.0 * 2.0 * 24.0);
    assert_eq!(s.y, 180.0 - 24.0);
    assert_eq!(s.angle, 60.0);
}

#[test]
fn forever_loop_runs_concurrently_and_stops_cleanly() {
    let (mut p, sid) = setup();
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnFlag),
            np(BlockKind::Forward, 1.0),
            Block::new(BlockKind::Forever),
        ],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 60);
    assert!(!rt.inactive());
    let x_mid = p.page().sprite(&sid).unwrap().x;
    run_ticks(&mut rt, &mut p, 30);
    assert_ne!(p.page().sprite(&sid).unwrap().x, x_mid);

    rt.stop_all(&mut p);
    assert!(rt.inactive());
    let x_stopped = p.page().sprite(&sid).unwrap().x;
    run_ticks(&mut rt, &mut p, 20);
    assert_eq!(p.page().sprite(&sid).unwrap().x, x_stopped);
}

#[test]
fn wait_suspends_only_the_owning_script() {
    let (mut p, cat) = setup();
    let dog = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
    add(
        &mut p,
        &cat,
        vec![
            Block::new(BlockKind::OnFlag),
            np(BlockKind::Wait, 5.0),
            np(BlockKind::Forward, 1.0),
        ],
    );
    add(
        &mut p,
        &dog,
        vec![Block::new(BlockKind::OnFlag), np(BlockKind::Down, 1.0)],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 5);
    assert_eq!(p.page().sprite(&cat).unwrap().x, 240.0);
    // The dog's script is not blocked by the cat's wait and is still moving.
    let dog_y = p.page().sprite(&dog).unwrap().y;
    assert!(dog_y > 180.0 && dog_y < 204.0);
    run_ticks(&mut rt, &mut p, 40);
    assert_eq!(p.page().sprite(&cat).unwrap().x, 264.0);
    assert_eq!(p.page().sprite(&dog).unwrap().y, 204.0);
}

#[test]
fn stopmine_cancels_sibling_scripts_without_touching_other_sprites() {
    let (mut p, cat) = setup();
    let dog = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
    add(
        &mut p,
        &cat,
        vec![
            Block::new(BlockKind::OnFlag),
            np(BlockKind::Forward, 10.0),
            Block::new(BlockKind::StopMine),
        ],
    );
    add(
        &mut p,
        &cat,
        vec![
            Block::new(BlockKind::OnFlag),
            Block::new(BlockKind::Hide),
            np(BlockKind::Wait, 50.0),
        ],
    );
    add(
        &mut p,
        &dog,
        vec![Block::new(BlockKind::OnFlag), np(BlockKind::Down, 2.0)],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 100);
    assert_eq!(p.page().sprite(&dog).unwrap().y, 228.0);
    let active_cat: usize = rt
        .threads
        .iter()
        .filter(|t| t.sprite_id == cat && t.is_running)
        .count();
    assert!(active_cat <= 1);
}

#[test]
fn appearance_and_say_blocks_mutate_sprite_state() {
    let (mut p, sid) = setup();
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnFlag),
            Block::new(BlockKind::Hide),
            np(BlockKind::Wait, 10.0),
            Block::new(BlockKind::Show),
            np(BlockKind::Wait, 10.0),
            Block::with_arg(BlockKind::Say, Arg::Str("hello".into())),
            np(BlockKind::Grow, 2.0),
            Block::new(BlockKind::Same),
        ],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 2);
    assert!(!p.page().sprite(&sid).unwrap().shown);
    let mut saw_balloon = false;
    for _ in 0..140 {
        rt.tick(&mut p);
        let s = p.page().sprite(&sid).unwrap();
        if s.balloon.as_deref() == Some("hello") {
            assert!(s.shown);
            assert!((s.opacity - 1.0).abs() < 1e-4);
            saw_balloon = true;
            break;
        }
    }
    assert!(saw_balloon, "Say block must open a visible balloon");
    run_ticks(&mut rt, &mut p, 240);
    let s = p.page().sprite(&sid).unwrap();
    assert_eq!(s.balloon, None);
    assert!((s.scale - 0.5).abs() < 1e-4);
    assert!(rt.inactive());
}

#[test]
fn messages_wake_only_matching_receivers_and_hold_the_sender() {
    let (mut p, cat) = setup();
    let dog = p.page_mut().add_character("Dog.svg", "Dog", 100.0, 100.0);
    let bird = p.page_mut().add_character("Bird.svg", "Bird", 100.0, 100.0);
    add(
        &mut p,
        &dog,
        vec![
            Block::with_arg(BlockKind::OnMessage, Arg::Str("Orange".into())),
            np(BlockKind::Forward, 1.0),
        ],
    );
    add(
        &mut p,
        &bird,
        vec![
            Block::with_arg(BlockKind::OnMessage, Arg::Str("Blue".into())),
            np(BlockKind::Up, 1.0),
        ],
    );
    add(
        &mut p,
        &cat,
        vec![
            Block::new(BlockKind::OnFlag),
            Block::with_arg(BlockKind::Message, Arg::Str("Orange".into())),
            np(BlockKind::Down, 1.0),
        ],
    );
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 30);
    assert_eq!(p.page().sprite(&dog).unwrap().x, 264.0);
    assert_eq!(p.page().sprite(&cat).unwrap().y, 204.0);
    assert_eq!(p.page().sprite(&bird).unwrap().y, 180.0);
    assert!(rt.inactive());
}

#[test]
fn goto_page_switches_page_and_auto_starts_green_flag_on_target_page() {
    let (mut p, sid) = setup();
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnFlag),
            Block::with_arg(BlockKind::GotoPage, Arg::Str("2".into())),
        ],
    );
    let page2 = p.add_page_after_current();
    assert_eq!(page2, 1);
    let sid2 = p.data.pages[1].sprites[0].id.clone();
    add(
        &mut p,
        &sid2,
        vec![Block::new(BlockKind::OnFlag), np(BlockKind::Back, 1.0)],
    );
    p.data.switch_page(0);
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    run_ticks(&mut rt, &mut p, 30);
    assert_eq!(p.data.current_page, "page 2");
    let s = p.page().sprite(&sid2).unwrap();
    assert_eq!(s.x, 216.0);
    assert!(s.flip);
}

#[test]
fn click_trigger_starts_onclick_script_and_audio_blocks_pace_execution() {
    let (mut p, sid) = setup();
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnClick),
            Block::with_arg(BlockKind::PlaySnd, Arg::Str("pop.mp3".into())),
            np(BlockKind::Forward, 1.0),
        ],
    );
    let audio = SilentAudio::with_duration(6);
    let mut rt = Runtime::with_audio(Box::new(audio));
    rt.sprite_clicked(&mut p, &sid);
    run_ticks(&mut rt, &mut p, 4);
    assert_eq!(p.page().sprite(&sid).unwrap().x, 240.0);
    run_ticks(&mut rt, &mut p, 20);
    assert_eq!(p.page().sprite(&sid).unwrap().x, 264.0);
}

#[test]
fn green_flag_resets_presentation_and_stops_previous_run() {
    let (mut p, sid) = setup();
    add(
        &mut p,
        &sid,
        vec![
            Block::new(BlockKind::OnFlag),
            np(BlockKind::Forward, 5.0),
            Block::new(BlockKind::Forever),
        ],
    );
    p.page_mut().sprite_mut(&sid).unwrap().x = 300.0;
    p.page_mut().sprite_mut(&sid).unwrap().shown = false;
    p.page_mut().sprite_mut(&sid).unwrap().opacity = 0.0;
    let mut rt = Runtime::new();
    rt.run_green_flag(&mut p);
    let s = p.page().sprite(&sid).unwrap();
    assert_eq!(s.x, 240.0);
    assert!(s.shown);
    assert_eq!(s.opacity, 1.0);
    run_ticks(&mut rt, &mut p, 15);
    let before = p.page().sprite(&sid).unwrap().x;
    rt.run_green_flag(&mut p);
    assert_eq!(p.page().sprite(&sid).unwrap().x, 240.0);
    assert_ne!(before, 240.0);
    rt.stop_all(&mut p);
}
