# ZapFast Glass

[ZapFast](https://github.com/crmne/zapfast), the fast native WhatsApp client, in a darker WhatsApp-green look with a Liquid Glass message box and menus.

![A chat in ZapFast Glass](/glass/screenshots/chat.jpg)

This is a personal, unofficial build of ZapFast by Carmine Paolino. Everything that makes the app fast and good is his work; this repository only changes how it looks and adds a few small things. It follows every new ZapFast release automatically.

## What is different

- **The look.** WhatsApp's dark greens, a near-black chat, darker incoming bubbles, and quoted replies as a soft card.
- **Glass where it helps.** The message box floats over the chat as a pane of Liquid Glass, with messages scrolling underneath. Menus, pop-ups, the emoji picker and dialogs are glass too. Everything else stays flat and quick.
- **Your colour.** Settings > Appearance > Bubble colour changes the colour of your own bubbles and the accents that go with it.
- **Doodles on or off.** Settings > Appearance > Chat doodles.
- **Swipe to reply.** Two fingers to the right over a message on the trackpad.
- **Read now, tell them later.** Settings > Privacy > Defer read receipts keeps a chat unread while you look at it, until you reply, mark it as read, or press **Send read receipts** under the newest message. By [@shauryajmathur](https://github.com/shauryajmathur).
- **Wrapped.** A chat's year as a show: open any group or chat, press ⋯ and choose **Wrapped**. Who never shuts up, who vanished, whose word it is, sixteen scenes of it, and a card at the end to send. **Make a video** turns it into an upright MP4 for the group. Everything is counted on your Mac. The video is after an idea by @shauryajmathur.
- **Load entire year.** In a chat's ⋯ menu: fetches everything since January from your phone, in the background, to scroll through, search and wrap. After an idea by @shauryajmathur.
- **Voice messages as text.** Press **Transcribe** beside a voice message's length. It runs on your Mac, offline, with NVIDIA's Parakeet model (English) or Nemotron (some thirty languages, Hindi and Arabic among them), after a download of about half a gigabyte the first time. Light enough for a MacBook Air with 8 GB. If you would rather not keep a model, Settings can send the voice messages you pick to Groq instead, with your own free key. By @shauryajmathur.
- **Listen before you send.** An audio file you attach has a play button. Also by @shauryajmathur.
- **Archived in one click**, at the top of the side rail with its unread count.
- A message you send rises out of the message box; clicking the chat background leaves the message box.

![Blue bubbles, no doodles](/glass/screenshots/blue.jpg)

## Install

For Macs with Apple silicon (M1 or newer).

1. Download `ZapFast-v…-macos-arm64.zip` from the [latest release](https://github.com/AGdxb/zapfast-glass/releases/latest) and unzip it.
2. Move **ZapFast** into your Applications folder.
3. The app is not signed with a paid Apple developer account, so macOS will refuse to open a downloaded copy. Tell it this one is fine, once, in Terminal:

   ```sh
   xattr -dr com.apple.quarantine /Applications/ZapFast.app
   ```

4. Open ZapFast and link it from your phone: WhatsApp > Settings > Linked devices > Link a device.

If you already use the original ZapFast, this replaces it and keeps your chats and settings. To get this look, choose the Messages theme in Settings > Appearance (a fresh install starts in it).

## Updates

The app updates itself from this repository, so an update keeps the look. It tells you when a new version is out and installs it when you say so. It installs nothing that was not signed with this build's own key.

After an update macOS may ask for your Mac password once, to let the new copy read the key that protects your chat archive. Choose **Always Allow**.

Version numbers follow ZapFast's: `0.21.301` is ZapFast 0.21.3, build 1 of this look.

## How it keeps up with ZapFast

A [workflow](/.github/workflows/glass.yml) checks four times a day for a new ZapFast release. When there is one it merges it into this build, runs the tests, builds and signs the app and publishes it here, and the app on each Mac picks it up. If ZapFast and this build ever change the same lines, it opens an issue instead of publishing anything, and the last version keeps working.

The details, and how to build it yourself, are in [glass/MAINTAINING.md](/glass/MAINTAINING.md).

## Good to know

- ZapFast is not made by WhatsApp or Meta. Using an unofficial client may be against WhatsApp's terms of service and could get an account suspended.
- Problems with the look, the glass, colours, swipe to reply or updates of this build belong [here](https://github.com/AGdxb/zapfast-glass/issues). Everything else about ZapFast: see the [original project](https://github.com/crmne/zapfast), and check there that it happens in the original app too before reporting it.
- If you like the app, [support its author](https://github.com/sponsors/crmne).

## Licence

MIT, like ZapFast: see [LICENSE](/LICENSE).
