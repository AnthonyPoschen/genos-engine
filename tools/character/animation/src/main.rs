use clap::Parser;
use genos_character_animation::{key, read, rig, write, Result, SKEL};
use std::process::ExitCode;
mod actions;
mod animator;
mod body;
mod carry;
mod check;
mod clipsets;
mod gloves;
mod limits;
mod link;
mod locomotion;
mod looks;
mod place;
mod scene;
mod sheets;
mod twist;
mod upper;
/// Offline soldier animation authoring and gates. Run at the repository root.
#[derive(Parser)]
enum Command {
    /// Render directional gait cycles.
    RenderSheets(sheets::Sheets),
    /// Render selected views at fractions of a cycle.
    RenderViews(sheets::Views),
    /// Assemble the A3 animation review sheets.
    RenderA3(sheets::Review),
    /// Align a render to a reference silhouette.
    RefOverlay(sheets::Overlay),
    /// Render editor carry sequences.
    CarrySheet(sheets::Carry),
    /// Compare aim rows.
    AimSheet(sheets::Aim),
    /// Compare aim, carry or neck views.
    #[command(name = "a8-sheet")]
    A8Sheet(sheets::Compare),
    /// Render posed-check clips.
    Renders(sheets::Renders),
    /// Solve and gate aim, carry, recoil and reload poses.
    Upper(upper::Options),
    /// Inspect selected steep aim rows.
    SteepProbe(upper::Probe),
    /// Rebuild selected rifle aim rows.
    GridRows(upper::GridOptions),
    /// Prepare animator, slot and socket commands for the dressed soldier.
    LinkDressed(link::Options),
    /// Measure torso twist in baked clips.
    TwistProbe(twist::Options),
    /// Generate the five neck poses.
    LookClips(looks::Options),
    /// Measure keys past joint limits.
    LimitProbe(limits::Options),
    /// Solve weapon actions and write reach markers.
    Actions(actions::Options),
    /// Convert virtual and split spine and neck tracks in place.
    Clipsets(clipsets::Options),
    /// Prepare test clip sets and animator for `scene_tests.sh`.
    SceneFixtures(scene::Options),
    /// Check skinned gloves against the dressed kit.
    CheckGloves(gloves::Options),
    /// Solve the low ready carry pose from `aim_idle`.
    Carry(carry::Options),
    /// Place a weapon or its default attachment for import.
    PlaceRifle(place::Options),
    /// Rebuild the directional animator using measured clip speeds.
    Animator(animator::Options),
    /// Measure motion, contact, joint angles and turn endpoints.
    CheckLocomotion(check::Options),
    /// Generate free, crouched, aimed and turning cycles.
    Locomotion(locomotion::Options),
}
fn run() -> Result {
    match Command::parse() {
        Command::RenderSheets(a) => sheets::sheets(&a),
        Command::RenderViews(a) => sheets::views(&a),
        Command::RenderA3(a) => sheets::review(&a),
        Command::RefOverlay(a) => sheets::overlay(&a),
        Command::CarrySheet(a) => sheets::carry(&a),
        Command::AimSheet(a) => sheets::aim(&a),
        Command::A8Sheet(a) => sheets::compare(&a),
        Command::Renders(a) => sheets::renders(&a),
        Command::Upper(a) => upper::run(&a),
        Command::SteepProbe(a) => upper::probe(&a),
        Command::GridRows(a) => upper::rows(&a),
        Command::LinkDressed(args) => link::run(&args),
        Command::TwistProbe(args) => twist::run(&args),
        Command::LookClips(args) => looks::run(&args),
        Command::LimitProbe(args) => limits::run(&args),
        Command::Actions(args) => actions::run(&args),
        Command::Clipsets(args) => clipsets::run(&args),
        Command::SceneFixtures(args) => scene::run(&args),
        Command::CheckGloves(args) => gloves::run(&args),
        Command::Carry(args) => carry::run(&args),
        Command::PlaceRifle(args) => place::run(&args),
        Command::Animator(args) => animator::run(&args),
        Command::CheckLocomotion(args) => check::run(&args),
        Command::Locomotion(args) => locomotion::run(&args),
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
