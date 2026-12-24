// The switch: published as sw.js, it ends every worker of this page (docs/studio/offline.md, "If something is wrong"). It takes over at once, puts away
// what the workers have stored, and is gone. It answers for nothing, so the page comes from the network again. Open pages go on. The library is not touched.
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil((async () => {
  const ours = (await caches.keys()).filter((k) => k.startsWith('tmds-toolkit.site.'));
  await Promise.all(ours.map((k) => caches.delete(k)));
  await self.registration.unregister();
})()));
