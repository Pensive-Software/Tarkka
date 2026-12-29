use gpui::TestAppContext;
use model::fixtures::TARKKA;

use super::*;
use crate::pull_requests::look::AMBER;

fn reads(source: &str, cx: &mut TestAppContext) -> SavedFilters {
    cx.update(|cx| {
        declare_settings(cx);
        let problems = Settings::load_project(TARKKA, source, cx);
        assert!(problems.is_empty(), "{problems:?}");
        SavedFilters::of(TARKKA, cx)
    })
}

#[gpui::test]
fn filters_read_back_from_the_file_as_they_were(cx: &mut TestAppContext) {
    reads("[project]\nid = \"7f3a\"\n", cx);
    let mut narrow = Filter::of([
        Value::State(State::ChecksFailed),
        Value::Review(Reviewed::NewSince),
        Value::Author("leif".into()),
        Value::Label("From a \"harbor\"".into()),
        Value::Folder("berths".into()),
        Value::Base("release/2.0".into()),
        Value::Size(Size { from: 3, to: 6 }),
    ]);
    narrow.text = "Berths: ".into();
    let huge = Filter::of([Value::Size(Size::between(Some(1000), None))]);
    let saved = SavedFilters {
        filters: vec![
            SavedFilter::new("Mine".into(), Some(IconName::Rocket), AMBER, &narrow),
            SavedFilter::new("Huge".into(), None, GRAY, &huge),
        ],
    };
    let source = cx.update(|cx| {
        assert!(saved.save(TARKKA, cx));
        cx.global::<Settings>()
            .project_source(TARKKA)
            .unwrap()
            .to_string()
    });
    assert!(source.contains("[project]\nid = \"7f3a\""), "{source}");
    let read = reads(&source, cx);
    assert_eq!(read, saved);
    let [mine, theirs] = &read.filters[..] else {
        panic!("{source}")
    };
    assert_eq!((mine.filter(), theirs.filter()), (narrow, huge));
    assert_eq!((mine.icon(), mine.color()), (Some(IconName::Rocket), AMBER));

    let source = cx.update(|cx| {
        assert!(SavedFilters::default().save(TARKKA, cx));
        cx.global::<Settings>()
            .project_source(TARKKA)
            .unwrap()
            .to_string()
    });
    assert!(!source.contains("pull_requests"), "{source}");
}

#[gpui::test]
fn a_filter_written_by_hand_reads_as_close_as_it_can(cx: &mut TestAppContext) {
    let source = "[[pull_requests.filters]]\nname = \"Mid\"\nicon = \"toaster\"\ncolor = \"mauve\"\nmin_lines = 60\nmax_lines = 70\n";
    let read = reads(source, cx);
    let filter = &read.filters[0];
    assert_eq!((filter.icon(), filter.color()), (None, GRAY));
    let size = filter.filter().size().unwrap();
    assert_eq!(size.lines(), (Some(50), Some(100)));
}
