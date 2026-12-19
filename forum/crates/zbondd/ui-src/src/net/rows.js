/** Row that navigates on click (links and buttons inside keep their own action). `href` is always a #/… route. */
export function rowGo(ev, href) {
  if (ev.target.closest && ev.target.closest('a, button')) return;
  location.hash = href;
}
