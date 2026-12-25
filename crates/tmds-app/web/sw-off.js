// The switch: published as sw.js, it ends every service worker of this page. It takes over at once, puts away what the workers have stored, and is gone. It
// answers for nothing, so the page comes from the network again. Open pages go on. The library is not touched.
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil((async () => {
  const ours = `tmds-toolkit.site.${new URL('./', self.location).pathname}.`;
  for (const k of await caches.keys()) if (k.startsWith(ours)) await caches.delete(k);
  await self.registration.unregister();
})()));
