// Notifications only (Android Chrome cannot show `new Notification` from a page). Registered with the scope
// ./notify/, which holds no page: this worker controls nothing, has no fetch handler and never sees a request.
// It only brings the app forward when a notification is tapped.
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));
self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  const app = new URL('../', self.registration.scope).href;
  const hash = (e.notification.data && typeof e.notification.data.hash === 'string' && /^#\/[a-z0-9/?=&-]*$/i.test(e.notification.data.hash)) ? e.notification.data.hash : '';
  e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((list) => {
    const c = list.find((x) => x.url.startsWith(app));
    if (c) return c.focus();
    return self.clients.openWindow(app + hash);
  }));
});
