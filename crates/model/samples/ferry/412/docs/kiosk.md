# Setting up a kiosk

Each kiosk reads `kiosk.toml` when it starts.

| Setting | Without it | |
| --- | --- | --- |
| `currency` | `"EUR"` | What every price is in |
| `idle_secs` | `60` | Goes back to the start after this long without a touch |
| `payment_attempts` | `3` | How often a card is charged before giving up |
| `retry_ms` | `250` | How long to wait before the second attempt, doubled for each one after |
