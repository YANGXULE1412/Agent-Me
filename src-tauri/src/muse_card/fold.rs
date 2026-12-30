//! Store logical dimensions across displays. The current outer position and
//! monitor work area are physical pixels, including on left/upper monitors.
use super::{HEIGHT, WIDTH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
  pub size: (f64, f64),
  pub top_left: (i32, i32),
  pub pinned: bool,
  pub collapsed: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Screen {
  pub origin: (i32, i32),
  pub size: (u32, u32),
  pub scale: f64,
}

// Clamp after rounding to native pixels. Negative origins and coordinates
// close to i32::MAX must not wrap when computing the far edge.
fn fit(pos: i32, origin: i32, span: u32, extent: f64, scale: f64) -> i32 {
  let free = span.saturating_sub((extent * scale).round() as u32);
  pos.clamp(origin, origin.saturating_add_unsigned(free))
}

// Return the new saved layout only after the entire native change succeeds.
// On a partial failure the caller keeps its old state and can retry.
pub(super) fn change(
  saved: Option<Layout>, current: Layout, screen: Screen,
  mut apply: impl FnMut(Layout) -> Result<(), String>,
) -> Result<Option<Layout>, String> {
  let Screen { scale, origin: (x, y), size: (width, height) } = screen;
  if !scale.is_finite() || scale <= 0. || width == 0 || height == 0 {
    return Err("桌面卡片屏幕无效".into());
  }
  let mut target = match saved {
    Some(layout) => Layout {
      size: (
        layout.size.0.max(WIDTH).min(width as f64 / scale),
        layout.size.1.max(HEIGHT).min(height as f64 / scale),
      ),
      ..layout
    },
    None => Layout { size: (60., 184.), pinned: true, collapsed: true, ..current },
  };
  target.top_left = (
    fit(current.top_left.0, x, width, target.size.0, scale),
    fit(current.top_left.1, y, height, target.size.1, scale),
  );
  if let Err(error) = apply(target) {
    apply(current).map_err(|_| "桌面卡片恢复失败")?;
    return Err(error);
  }
  Ok(saved.is_none().then_some(current))
}

#[cfg(test)]
mod tests {
  use super::*;

  const NORMAL: Layout = Layout {
    size: (481., 301.), top_left: (100, 60), pinned: false, collapsed: false,
  };
  const SCREEN: Screen = Screen {
    origin: (0, 46), size: (2560, 1354), scale: 2.,
  };

  #[test]
  fn round_trip_preserves_pin_and_the_dragged_anchor() {
    for pinned in [false, true] {
      let normal = Layout { pinned, ..NORMAL };
      let mut actual = normal;
      let saved = change(None, normal, SCREEN, |new| { actual = new; Ok(()) }).unwrap();
      assert_eq!(saved, Some(normal));
      assert_eq!(actual, Layout { size: (60., 184.), pinned: true, collapsed: true, ..normal });
      actual.top_left = (-1200, 250);
      let moved = Screen { origin: (-1600, 20), size: (1600, 1000), scale: 1.25 };
      let saved = change(saved, actual, moved, |new| { actual = new; Ok(()) }).unwrap();
      assert_eq!(saved, None);
      assert_eq!(actual, Layout { top_left: (-1200, 250), ..normal });
    }
  }

  #[test]
  fn clamps_to_current_work_area_in_physical_pixels() {
    let folded = Layout { size: (60., 184.), top_left: (2510, 1370), collapsed: true, pinned: true };
    let mut actual = folded;
    change(Some(NORMAL), folded, SCREEN, |new| { actual = new; Ok(()) }).unwrap();
    assert_eq!(actual, Layout { top_left: (1598, 798), ..NORMAL });
    let huge = Layout { size: (3000., 2500.), ..NORMAL };
    change(Some(huge), folded, SCREEN, |new| { actual = new; Ok(()) }).unwrap();
    assert_eq!(actual, Layout { size: (1280., 677.), top_left: (0, 46), ..NORMAL });
    let screen = Screen { origin: (-900, -600), size: (900, 590), scale: 1.5 };
    change(Some(NORMAL), folded, screen, |new| { actual = new; Ok(()) }).unwrap();
    assert_eq!(actual, Layout { top_left: (-722, -462), ..NORMAL });
  }

  #[test]
  fn failed_resize_or_notification_rolls_back_in_both_directions() {
    let folded = Layout { size: (60., 184.), collapsed: true, pinned: true, ..NORMAL };
    for (saved, before) in [(None, NORMAL), (Some(NORMAL), folded)] {
      let mut actual = before;
      let mut attempts = 0;
      let result = change(saved, before, SCREEN, |new| {
        actual = new;
        attempts += 1;
        if attempts == 1 { return Err("simulated native failure".into()); }
        Ok(())
      });
      assert!(result.is_err());
      assert_eq!(attempts, 2);
      assert_eq!(actual, before);
    }
  }

  #[test]
  fn invalid_monitor_does_not_mutate_the_window() {
    for scale in [0., -1., f64::NAN, f64::INFINITY] {
      let screen = Screen { scale, ..SCREEN };
      assert!(change(None, NORMAL, screen, |_| panic!("invalid scale")).is_err());
    }
    let screen = Screen { size: (0, 0), ..SCREEN };
    assert!(change(None, NORMAL, screen, |_| panic!("missing work area")).is_err());
  }
}
