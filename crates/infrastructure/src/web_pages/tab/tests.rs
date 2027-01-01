use super::frames::node;
use super::*;

#[test]
fn a_frame_is_found_within_others() {
    let tree = json!({"frame": {"id": "a"}, "childFrames": [
        {"frame": {"id": "b"}},
        {"frame": {"id": "c"}, "childFrames": [{"frame": {"id": "d", "url": "x"}}]},
    ]});
    assert_eq!(node(&tree, "d").unwrap()["frame"]["url"], "x");
    assert!(node(&tree, "e").is_none());
}
