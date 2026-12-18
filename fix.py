import os
src = os.environ.get("COOKBOOK_SOURCE", "recipes/wip/wayland/niri/source")
path = os.path.join(src, "src/backend/redox.rs")
if os.path.exists(path):
    with open(path, "r") as f:
        content = f.read()
    start_str = "impl PointerAxisEvent<RedoxInputBackend> for RedoxAxisEvent {"
    if start_str in content:
        start_idx = content.find(start_str)
        correct_block = """impl PointerAxisEvent<RedoxInputBackend> for RedoxAxisEvent {
    fn amount(&self, axis: Axis) -> Option<f64> {
        match axis {
            Axis::Horizontal => Some(-self.dx * 15.),
            Axis::Vertical => Some(-self.dy * 15.),
        }
    }

    fn amount_v120(&self, axis: Axis) -> Option<f64> {
        match axis {
            Axis::Horizontal => Some(-self.dx * 120.),
            Axis::Vertical => Some(-self.dy * 120.),
        }
    }

    fn source(&self) -> AxisSource {
        AxisSource::Wheel
    }

    fn relative_direction(&self, _axis: Axis) -> AxisRelativeDirection {
        AxisRelativeDirection::Identical
    }
}"""
        end_idx = content.find("impl ", start_idx + len(start_str))
        if end_idx == -1:
            end_idx = len(content)
        content = content[:start_idx] + correct_block + content[end_idx:]
        with open(path, "w") as f:
            f.write(content)
