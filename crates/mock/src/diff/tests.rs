use super::*;

#[test]
fn identical_renders_have_no_diff() {
    let image = RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]));
    assert!(diff(&image, &image.clone()).is_none());
}

#[test]
fn a_changed_pixel_is_counted_boxed_and_marked() {
    let before = RgbaImage::from_pixel(8, 8, Rgba([90, 90, 90, 255]));
    let mut after = before.clone();
    after.put_pixel(2, 3, Rgba([0, 0, 0, 255]));
    after.put_pixel(5, 6, Rgba([0, 0, 0, 255]));
    let diff = diff(&before, &after).unwrap();
    assert_eq!(diff.changed, 2);
    assert_eq!(diff.bounds, (2, 3, 4, 4));
    assert_eq!(*diff.image.get_pixel(2, 3), MARK);
    assert_ne!(*diff.image.get_pixel(0, 0), MARK);
}

#[test]
fn a_new_size_changes_everything() {
    let before = RgbaImage::new(4, 4);
    let after = RgbaImage::new(4, 5);
    assert_eq!(diff(&before, &after).unwrap().changed, 20);
}
