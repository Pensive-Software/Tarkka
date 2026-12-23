use gpui::prelude::*;

use super::FolderField;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("folder_field", "gallery", || {
            crate::Gallery::new("Folder field")
                .section(
                    "Folders",
                    [
                        ("Default", r"C:\Users\sam\AppData\Local\Tarkka"),
                        ("Picked", "/home/sam/.cache/tarkka"),
                        (
                            "Long",
                            "/Volumes/Projects/clients/northwind/tooling/caches/tarkka",
                        ),
                    ]
                    .map(|(label, folder)| {
                        (label, FolderField::new(label, folder).into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(640., 300.),
    ]
}
