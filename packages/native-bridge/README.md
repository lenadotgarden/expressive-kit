# @kit/native-bridge

Zero-dependency bridge between the web app and the Tauri shell (`apps/tauri`). It talks to the shell through
`window.__TAURI_INTERNALS__.invoke` (what `@tauri-apps/api` does) so the web bundle does not grow, and falls back to
web APIs (`navigator.vibrate`, `Notification`) in a plain browser.

```ts
import { installNativeBridge, haptic, notify, publishSnapshot, onDeepLink } from '@kit/native-bridge';
import { setHapticsBackend } from '@kit/ui';

installNativeBridge({ setHapticsBackend }); // routes @kit/ui haptics to UIKit feedback generators on iOS
onDeepLink((url) => router.navigate(url.pathname)); // kit://item/123
await publishSnapshot({ v: 1, date, done, total, streak, next }); // iOS widget
```

Hook point: `@kit/ui` already exposes `setHapticsBackend`; call `installNativeBridge` once in `the app's entry`.
Nothing here imports `@kit/ui`, so the package stays reusable and testable in Node.
