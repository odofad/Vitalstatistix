//! What `stix setup node` says about the service that comes with smartmontools. stix doesn't use
//! it, and it fails on a real machine whose disks have no SMART, which stix then reports as UNIT.

use crate::cmd;

/// Its name in every Ubuntu release; `smartd` is an alias.
const SERVICE: &str = "smartmontools.service";

/// The line for setup to print.
const HINT: &str = "smartmontools.service failed, as expected on a machine without SMART disks; to switch it off: \
                    sudo systemctl disable --now smartmontools && sudo systemctl reset-failed smartmontools";

/// How a tool ended and what it wrote; `None` when it isn't installed, hung or was killed.
type Answer = Option<(i32, String)>;

/// The line to print on this machine, if there is one. Nothing is switched off here.
pub fn hint() -> Option<&'static str> {
    hint_with(|tool, args| {
        let r = cmd::capture(tool, args, None, cmd::SHORT).ok()?;
        Some((r.status.code()?, r.stdout))
    })
}

/// [`hint`] with the way to run a tool given.
fn hint_with(run: impl Fn(&str, &[&str]) -> Answer) -> Option<&'static str> {
    let (failed, _) = run("systemctl", &["is-failed", "--quiet", SERVICE])?;
    (failed == 0 && no_smart_disk(run)).then_some(HINT)
}

/// Whether smartctl says for certain that no disk here has SMART. A disk that it can't open or
/// that says nothing about it, as behind some RAID controllers, may have it.
fn no_smart_disk(run: impl Fn(&str, &[&str]) -> Answer) -> bool {
    let Some((0, disks)) = run("smartctl", &["--scan"]) else { return false };
    // `/dev/sda -d scsi # /dev/sda, SCSI device`
    disks.lines().map(|l| l.split('#').next().unwrap_or_default()).filter(|l| !l.trim().is_empty()).all(|disk| {
        let args: Vec<&str> = std::iter::once("-i").chain(disk.split_whitespace()).collect();
        run("smartctl", &args).is_some_and(|(_, about)| {
            let mut support = about.lines().filter_map(|l| l.strip_prefix("SMART support is:")).peekable();
            support.peek().is_some() && support.all(|s| s.trim_start().starts_with("Unavailable"))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: &str = "SMART support is:     Unavailable - device lacks SMART capability.\n";
    const SOME: &str = "SMART support is: Available - device has SMART capability.\nSMART support is: Enabled\n";

    /// The hint where the service `failed`, `--scan` gives this, and `-i` this for each disk.
    fn with(failed: bool, scan: Answer, disks: &[(&str, Answer)]) -> bool {
        let run = |tool: &str, args: &[&str]| match (tool, args) {
            ("systemctl", ["is-failed", "--quiet", SERVICE]) => Some((i32::from(!failed), String::new())),
            ("smartctl", ["--scan"]) => scan.clone(),
            ("smartctl", ["-i", disk @ ..]) => disks.iter().find(|(d, _)| *d == disk.join(" ")).unwrap().1.clone(),
            _ => panic!("{tool} {args:?}"),
        };
        hint_with(run).is_some()
    }

    fn says(text: &str) -> Answer {
        Some((0, text.to_string()))
    }

    #[test]
    fn only_a_failed_service_without_smart_disks_gets_the_hint() {
        let two = "/dev/sda -d scsi # /dev/sda, SCSI device\n/dev/sdb -d sat # /dev/sdb [SAT], ATA device\n";
        let (a, b) = ("/dev/sda -d scsi", "/dev/sdb -d sat");
        assert!(with(true, says(""), &[]), "no disk at all");
        assert!(with(true, says(two), &[(a, says(NONE)), (b, Some((4, NONE.into())))]), "none of two");
        assert!(!with(false, says(""), &[]), "the service runs, or isn't there");
        assert!(!with(true, None, &[]), "no smartctl, or it hangs");
        assert!(!with(true, Some((1, String::new())), &[]), "it can't look");
        assert!(!with(true, says(two), &[(a, says(NONE)), (b, says(SOME))]), "one of two");
        let switched_off = "SMART support is: Available - device has SMART capability.\nSMART support is: Disabled\n";
        assert!(!with(true, says("/dev/sda -d scsi\n"), &[(a, says(switched_off))]));
        for unclear in [None, says(""), Some((2, "Smartctl open device: /dev/sda failed: Permission denied\n".into()))]
        {
            assert!(!with(true, says("/dev/sda -d scsi\n"), &[(a, unclear.clone())]), "can't tell: {unclear:?}");
        }
    }

    #[test]
    fn no_systemd_no_hint() {
        assert_eq!(hint_with(|_, _| None), None);
    }

    /// The help gives the same commands, the second one for any service.
    #[test]
    fn the_help_says_the_same() {
        let help = include_str!("../share/help.txt");
        for (command, in_help) in [
            ("sudo systemctl disable --now smartmontools", "sudo systemctl disable --now smartmontools"),
            ("sudo systemctl reset-failed smartmontools", "sudo systemctl reset-failed NAME"),
        ] {
            assert!(HINT.contains(command) && help.contains(in_help), "{command}");
        }
    }
}
