use gpui::prelude::*;

use super::TrustDialog;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("trust_dialog", "gallery", || {
            crate::Gallery::new("TrustDialog")
                .section(
                    "Asking",
                    [
                        (
                            "With the key for Not now",
                            TrustDialog::new("trust", "~/Projects/tarkka")
                                .not_now_keys(Some("Esc".into()))
                                .into_any_element(),
                        ),
                        (
                            "A long path",
                            TrustDialog::new(
                                "long",
                                "~/code/clients/northwind/infrastructure/terraform-modules",
                            )
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1120., 450.),
    ]
}
