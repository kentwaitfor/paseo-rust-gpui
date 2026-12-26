// Draws a number at each of these elements of the page. From Paseo's app.
(function(markers) {
  if (window.__paseoAnnotationMarkers) { window.__paseoAnnotationMarkers.update(markers); return true; }
  var host = document.createElement('div');
  host.style.cssText = 'position:fixed;top:0;left:0;width:0;height:0;z-index:2147483646;pointer-events:none;';
  (document.body || document.documentElement).appendChild(host);
  var badges = [];
  var current = markers;
  function clearBadges() {
    for (var i = 0; i < badges.length; i++) { if (badges[i].parentNode) badges[i].parentNode.removeChild(badges[i]); }
    badges = [];
  }
  function reposition() {
    clearBadges();
    for (var i = 0; i < current.length; i++) {
      var m = current[i];
      var el = null;
      try { el = document.querySelector(m.selector); } catch (e) { el = null; }
      if (!el) continue;
      var rect = el.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      var badge = document.createElement('div');
      badge.textContent = String(m.index);
      badge.style.cssText = 'position:fixed;min-width:18px;height:18px;padding:0 4px;border-radius:9px;background:#2563eb;color:#fff;font:600 11px/18px -apple-system,system-ui,sans-serif;text-align:center;box-shadow:0 1px 3px rgba(0,0,0,0.4);pointer-events:none;box-sizing:border-box;';
      badge.style.left = Math.max(0, rect.left) + 'px';
      badge.style.top = Math.max(0, rect.top) + 'px';
      host.appendChild(badge);
      badges.push(badge);
    }
  }
  var scheduled = false;
  function schedule() {
    if (scheduled) return;
    scheduled = true;
    requestAnimationFrame(function() { scheduled = false; reposition(); });
  }
  window.addEventListener('scroll', schedule, true);
  window.addEventListener('resize', schedule, true);
  window.__paseoAnnotationMarkers = {
    update: function(next) { current = next; schedule(); },
    destroy: function() {
      window.removeEventListener('scroll', schedule, true);
      window.removeEventListener('resize', schedule, true);
      clearBadges();
      if (host.parentNode) host.parentNode.removeChild(host);
      window.__paseoAnnotationMarkers = null;
    }
  };
  reposition();
  return true;
})
