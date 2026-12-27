# Konrul ↔ plyGround apps: the Android contract (v1)

This is what Konrul offers my other apps on Android (Sergi now, Tını and Raf later) and how an app
uses it. I kept it small and explicit on purpose: nothing in it changes how Konrul works with any other app (system
and third-party galleries, music players, file managers keep exactly today's behaviour).

Package ids: Konrul `com.plyg.airlink`; Sergi `com.plyg.sergi` (Tını and Raf later).

## 0. Protection

Konrul declares a permission all three parts below are guarded by:

```xml
<permission
    android:name="com.plyg.permission.AIRLINK_API"
    android:protectionLevel="signature" />
```

I sign my apps with Konrul's release key (`airlink-release.jks`; debug builds share my machine's debug key), so
they get it and no other app does. Apps declare `<uses-permission android:name="com.plyg.permission.AIRLINK_API" />`.

Every part carries a version so an app can tell an old Konrul: the status provider's `api_version` column
(this document: **1**). An app that finds no provider, or a lower version, hides what needs it.

## 1. Send to a computer (an app's "Send to computer" button)

An exported activity of Konrul, invisible (as ShareReceiverActivity), guarded by the permission:

| | |
|---|---|
| Action | `com.plyg.airlink.action.SEND_TO_DEVICE` |
| Data | `Intent.EXTRA_STREAM`: one `Uri` (or `ArrayList<Uri>` with `ACTION`… same action; Konrul reads both), `content://` uris the caller grants read on (`FLAG_GRANT_READ_URI_PERMISSION`, `ClipData` set for several) |
| `com.plyg.airlink.extra.DEVICE_ID` | optional `String`: a device id from the status provider (§2). Missing: Konrul's fling target (the computer last used, today's rule) |
| `com.plyg.airlink.extra.FROM_FLING` | optional `boolean`: Konrul behaves as for a fling (its short buzz, its "sent to …" note) |

Konrul copies the files while it holds the grant (as ShareReceiverActivity's fling path does) and sends them. The
result is reported by Konrul as today (its notification / transfer list); the caller gets `RESULT_OK` if Konrul took
the files, `RESULT_CANCELED` with `com.plyg.airlink.extra.ERROR` (`String`: `no_device`, `device_offline`,
`not_paired`, `read_failed`) if not — the caller may start it with `startActivityForResult`.

## 2. Status

A content provider of Konrul, authority `com.plyg.airlink.api`, read-only, guarded by the permission
(`android:readPermission`).

`content://com.plyg.airlink.api/status` — one row:

| Column | Type | |
|---|---|---|
| `api_version` | int | 1 |
| `fling_enabled` | int (0/1) | the user's fling setting (FlingDetector.enabled) |
| `fling_target` | string or null | the device id flings go to now |

`content://com.plyg.airlink.api/devices` — one row per paired computer:

| Column | Type | |
|---|---|---|
| `id` | string | Konrul's id of the device (what DEVICE_ID takes) |
| `name` | string | as Konrul shows it |
| `platform` | string | `linux` / `windows`; since API 4 also `android` for a paired phone, which Sergi sends to as well |
| `online` | int (0/1) | reachable now |
| `takes_fling` | int (0/1) | the device's own fling setting |

Konrul notifies `content://com.plyg.airlink.api/` (`ContentResolver.notifyChange`) when any of it changes, so an
app can keep its "Send to computer" list current.

## 3. Fling while a plyGround app is on screen

Konrul keeps detecting flings itself (one detector, one setting: FlingDetector). For **plyGround's apps only**
(`com.plyg.sergi`, later Tını's and Raf's), Konrul only tells that the phone was flung, and the app on screen says
what to send, with the accessibility service on or off:

- Konrul sends the ordered broadcast `com.plyg.airlink.action.FLUNG`, which only holders of the signature
  permission `com.plyg.permission.AIRLINK_API` receive.
- Sergi registers its receiver only while it is on screen (`onResume` to `onPause`, `RECEIVER_EXPORTED` on Android
  13 and later, with that permission), never in its manifest, so only the app in front answers.
- It answers in `onReceive` itself: `RESULT_OK` and `com.plyg.airlink.extra.URIS`, a string list of the uris of
  what it shows (the same rule as `/shown`'s `uri` column below). An empty list: nothing to send.

If no app answers, Konrul goes on as for any app: with the accessibility service it reads the screen, and asks an
older plyGround app the provider below. For those older Konruls Sergi keeps:

`content://<app package>.airlink/shown` (Sergi: `content://com.plyg.sergi.airlink/shown`), a provider of
the app, exported, guarded by the same permission (Konrul holds it as the declaring app). Its rows: what the app
shows now, one row per item:

| Column | Type | |
|---|---|---|
| `uri` | string | a `content://` uri Konrul can read: a MediaStore uri (Konrul has media access), or one of the app's provider (`content://com.plyg.sergi.airlink/file/<n>`, served by the same provider's `openFile`, for an item not in MediaStore) |
| `mime` | string | |
| `name` | string | the file's name |

No rows: nothing to send (Konrul says so, as today). Sergi's rows: the selection if there is one, else the photo or
video open in the viewer/player, else nothing (a grid alone sends nothing).

Order in ForegroundContent for a plyGround app: the broadcast's answer first, then this provider, then the screen
read through the accessibility service. Every other app: unchanged.

## 3a. A send's progress (v1.1)

A send's progress is shown while it runs: in Konrul's notification and in the app's own bar.

- **Konrul's notification:** a send started through §1 shows Konrul's transfer notification with its progress (as
  Konrul's own sends do), whether or not `FROM_FLING`.
- **The transfer's id:** `RESULT_OK` of §1 carries `com.plyg.airlink.extra.TRANSFER_ID` (`String`).
- **Its progress:** `content://com.plyg.airlink.api/transfers/<id>` (same permission), one row:

| Column | Type | |
|---|---|---|
| `id` | string | |
| `device_id` | string | where it goes |
| `name` | string | the file being sent now |
| `files_done`, `files_total` | int | |
| `bytes_done`, `bytes_total` | long | `bytes_total` 0 while unknown |
| `state` | string | `queued`, `running`, `done`, `failed`, `cancelled` |
| `error` | string or null | why it failed |

  Konrul notifies that uri on change (at most ~4 times a second while running, and once at the end). A finished
  transfer's row stays readable for a minute. Unknown id: no row.
- **Cancel (optional):** action `com.plyg.airlink.action.CANCEL_TRANSFER` with `TRANSFER_ID`, same protection as §1.

`api_version` becomes **2** once these are there; an app reading 1 shows no progress (Konrul's notification only).

## 4. Later (not in v1)

A channel between paired devices for apps' own messages (Sergi's AI jobs run on the computer's Sergi). Designed
with Sergi's desktop version.

## Testing it

Sergi's side lands after Konrul ships v1; until then Sergi hides "Send to computer". A quick check of Konrul's
side without Sergi: `adb shell content query --uri content://com.plyg.airlink.api/status` (from a shell, which
doesn't hold the permission, it is refused — run it from an app signed with the key, or temporarily from Konrul's
own debug build).
