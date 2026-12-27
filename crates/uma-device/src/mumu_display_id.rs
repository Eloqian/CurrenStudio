//! Package ownership of the last successful capture determines input eligibility.

use uma_core::DeviceError;

pub(crate) const MAX_DISPLAY_DIM: i32 = 4096;

fn checked_dims(res: Result<(i32, i32), DeviceError>) -> Result<(i32, i32), DeviceError> {
    let (w, h) = res?;
    if w <= 0 || h <= 0 || w > MAX_DISPLAY_DIM || h > MAX_DISPLAY_DIM {
        return Err(DeviceError::InvalidInput(format!(
            "invalid captured dimensions: {w}x{h}"
        )));
    }
    Ok((w, h))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CapturedDisplay {
    pub display_id: i32,
    pub dimensions: (i32, i32),
    /// The frame ID itself identifies this capture, even if a display ID is reused.
    pub generation: u64,
    pub verified_package_surface: bool,
}

/// A live display can outlast its package. Query the package for every capture.
pub(crate) fn resolve_capture_display(
    app_package: &str,
    package_id: i32,
    generation: u64,
    mut probe_dims: impl FnMut(i32) -> Result<(i32, i32), DeviceError>,
) -> Result<CapturedDisplay, DeviceError> {
    let (display_id, dimensions) = if package_id > 0 {
        match checked_dims(probe_dims(package_id)) {
            Ok(dims) => (package_id, dims),
            Err(_) => (0, checked_dims(probe_dims(0))?),
        }
    } else {
        (0, checked_dims(probe_dims(0))?)
    };
    Ok(CapturedDisplay {
        display_id,
        dimensions,
        generation,
        verified_package_surface: !app_package.trim().is_empty() && display_id == package_id,
    })
}

/// The package query can revoke a capture. It cannot select another input target.
pub(crate) fn resolve_input_display(
    captured: &mut Option<CapturedDisplay>,
    frame_id: Option<u64>,
    query_pkg: impl FnOnce() -> i32,
    probe_dims: impl FnOnce(i32) -> Result<(i32, i32), DeviceError>,
) -> Result<i32, DeviceError> {
    let display = captured
        .filter(|d| d.verified_package_surface && frame_id.is_none_or(|id| id == d.generation))
        .ok_or_else(|| {
            DeviceError::PreContactRejected("unverified or stale display capture".into())
        })?;
    if query_pkg() != display.display_id
        || probe_dims(display.display_id).ok() != Some(display.dimensions)
    {
        *captured = None;
        return Err(DeviceError::PreContactRejected(
            "package display or dimensions changed".into(),
        ));
    }
    Ok(display.display_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(id: i32, generation: u64) -> CapturedDisplay {
        resolve_capture_display("app", id, generation, |_| Ok((720, 1280))).unwrap()
    }

    fn input(
        current: &mut Option<CapturedDisplay>,
        frame: Option<u64>,
        package_id: i32,
    ) -> Result<i32, DeviceError> {
        resolve_input_display(current, frame, || package_id, |_| Ok((720, 1280)))
    }

    #[test]
    fn same_owner_resize_rotation_or_failed_probe_revokes_the_frame() {
        for dims in [
            Ok((1080, 1920)),
            Ok((1280, 720)),
            Err(DeviceError::NotConnected),
        ] {
            let mut current = Some(capture(4, 1));
            let err = resolve_input_display(
                &mut current,
                Some(1),
                || 4,
                |id| {
                    assert_eq!(id, 4);
                    dims
                },
            )
            .unwrap_err();
            assert!(err.is_definitive_pre_contact());
            assert!(current.is_none());
        }
    }

    #[test]
    fn updates_display_even_when_old_surface_still_has_dimensions() {
        let old = capture(2, 17);
        let mut current = Some(capture(9, 18));
        assert!(input(&mut current, Some(old.generation), 9).is_err());
        assert_eq!(input(&mut current, Some(18), 9).unwrap(), 9);
    }

    #[test]
    fn migrates_to_new_display_when_cached_surface_fails() {
        let surface = resolve_capture_display("app", 2, 1, |id| match id {
            2 => Err(DeviceError::SdkError {
                op: "query",
                code: -1,
            }),
            0 => Ok((720, 1280)),
            _ => unreachable!(),
        })
        .unwrap();
        assert_eq!((surface.display_id, surface.dimensions), (0, (720, 1280)));
        assert!(!surface.verified_package_surface);
        let mut current = Some(capture(5, 2));
        assert_eq!(input(&mut current, Some(2), 5).unwrap(), 5);
    }

    #[test]
    fn falls_back_to_uncached_zero_before_launch_then_attaches_when_app_starts() {
        let mut current = Some(capture(-1, 1));
        assert_eq!(current.unwrap().display_id, 0);
        assert!(input(&mut current, Some(1), 3).is_err());
        current = Some(capture(3, 2));
        assert_eq!(input(&mut current, Some(2), 3).unwrap(), 3);
    }

    #[test]
    fn propagates_error_when_both_package_and_zero_fail() {
        let err = resolve_capture_display("app", 3, 1, |_| {
            Err(DeviceError::SdkError {
                op: "nemu_capture_display(query)",
                code: -4,
            })
        })
        .unwrap_err();
        assert!(matches!(
            err,
            DeviceError::SdkError {
                op: "nemu_capture_display(query)",
                code: -4
            }
        ));
    }

    #[test]
    fn only_package_verified_zero_accepts_input() {
        let unknown = resolve_capture_display("", 0, 1, |_| Ok((720, 1280))).unwrap();
        assert!(input(&mut Some(unknown), None, 0).is_err());
        assert!(input(&mut Some(capture(-1, 2)), Some(2), 0).is_err());
        assert_eq!(input(&mut Some(capture(0, 3)), Some(3), 0).unwrap(), 0);
    }

    #[test]
    fn migration_revokes_generation_even_if_original_id_returns() {
        let mut current = Some(capture(4, 1));
        for package_id in [8, 4] {
            let err = input(&mut current, Some(1), package_id).unwrap_err();
            assert!(err.is_definitive_pre_contact());
        }
        current = Some(capture(4, 2));
        assert!(input(&mut current, Some(1), 4).is_err());
        assert_eq!(input(&mut current, Some(2), 4).unwrap(), 4);
    }
}
