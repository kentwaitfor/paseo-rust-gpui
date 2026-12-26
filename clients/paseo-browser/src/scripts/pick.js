// Lets the person choose an element of the page. From Paseo's app, but here the answer is a promise.
(function() {
  try { return pick(); } catch (err) { return { state: 'failed' }; }

  function pick() {
    if (document.readyState === 'loading' || !document.head || !document.documentElement) {
      return { state: 'loading' };
    }
    if (window.__paseoSelector) { window.__paseoSelector.destroy(); }
    var answer;
    var answered = new Promise(function(resolve) { answer = resolve; });
    var style = document.createElement('style');
    style.textContent = [
      '.__paseo-hover { outline: 2px solid #3b82f6 !important; outline-offset: 2px !important; cursor: crosshair !important; }',
      '.__paseo-select-mode, .__paseo-select-mode * { cursor: crosshair !important; user-select: none !important; }',
      '.__paseo-select-mode *, .__paseo-select-mode *::before, .__paseo-select-mode *::after { animation: none !important; transition: none !important; }',
      '.__paseo-select-mode :is(button, input, select, textarea):disabled { pointer-events: none !important; }',
      '.__paseo-select-mode iframe, .__paseo-select-mode video, .__paseo-select-mode audio { pointer-events: none !important; }',
      '.__paseo-hover-label { position: fixed; z-index: 2147483647; pointer-events: none; max-width: 360px; padding: 4px 8px; border-radius: 6px; background: rgba(24,24,27,0.96); color: #fff; font: 500 11px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace; box-shadow: 0 2px 10px rgba(0,0,0,0.35); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }',
      '.__paseo-hover-label .__paseo-tag { color: #93c5fd; }',
      '.__paseo-hover-label .__paseo-id { color: #fca5a5; }',
      '.__paseo-hover-label .__paseo-cls { color: #fcd34d; }',
      '.__paseo-hover-label .__paseo-dim { color: #a1a1aa; margin-left: 6px; }',
      '.__paseo-hover-label .__paseo-comp { color: #86efac; margin-left: 6px; }',
    ].join('\n');
    document.head.appendChild(style);
    document.documentElement.classList.add('__paseo-select-mode');
    var hoverLabel = document.createElement('div');
    hoverLabel.className = '__paseo-hover-label';
    hoverLabel.style.display = 'none';
    document.documentElement.appendChild(hoverLabel);
    var last = null;
    function escapeHtml(value) {
      return String(value).replace(/[&<>"]/g, function(ch) {
        return ch === '&' ? '&amp;' : ch === '<' ? '&lt;' : ch === '>' ? '&gt;' : '&quot;';
      });
    }
    function describeElement(el) {
      var tag = el.tagName ? el.tagName.toLowerCase() : 'node';
      var parts = ['<span class="__paseo-tag">' + escapeHtml(tag) + '</span>'];
      if (el.id) {
        parts.push('<span class="__paseo-id">#' + escapeHtml(el.id) + '</span>');
      }
      if (el.classList && el.classList.length) {
        var cls = Array.prototype.slice.call(el.classList, 0, 2)
          .filter(function(c) { return c.indexOf('__paseo') !== 0; })
          .map(function(c) { return '.' + escapeHtml(c); })
          .join('');
        if (cls) parts.push('<span class="__paseo-cls">' + cls + '</span>');
      }
      var comp = getReactSource(el);
      if (comp && comp.componentName) {
        parts.push('<span class="__paseo-comp">&lt;' + escapeHtml(comp.componentName) + '&gt;</span>');
      }
      var rect = el.getBoundingClientRect();
      parts.push('<span class="__paseo-dim">' + Math.round(rect.width) + '×' + Math.round(rect.height) + '</span>');
      return { html: parts.join(''), rect: rect };
    }
    function positionLabel(rect, e) {
      var lw = hoverLabel.offsetWidth || 0;
      var lh = hoverLabel.offsetHeight || 0;
      var top = rect.top - lh - 6;
      if (top < 4) top = rect.bottom + 6;
      if (top + lh > window.innerHeight - 4) top = Math.max(4, e.clientY - lh - 6);
      var left = rect.left;
      if (left + lw > window.innerWidth - 4) left = Math.max(4, window.innerWidth - lw - 4);
      if (left < 4) left = 4;
      hoverLabel.style.top = Math.round(top) + 'px';
      hoverLabel.style.left = Math.round(left) + 'px';
    }
    function onMove(e) {
      e.preventDefault();
      e.stopPropagation();
      if (last) last.classList.remove('__paseo-hover');
      var el = e.target;
      el.classList.add('__paseo-hover');
      last = el;
      try {
        var info = describeElement(el);
        hoverLabel.innerHTML = info.html;
        hoverLabel.style.display = 'block';
        positionLabel(info.rect, e);
      } catch (err) {
        hoverLabel.style.display = 'none';
      }
    }
    function buildSelector(el) {
      if (el.id) return '#' + el.id;
      var path = [];
      while (el && el.nodeType === 1) {
        var seg = el.tagName.toLowerCase();
        if (el.id) { path.unshift('#' + el.id); break; }
        var sib = el, nth = 1;
        while (sib = sib.previousElementSibling) { if (sib.tagName === el.tagName) nth++; }
        if (nth > 1) seg += ':nth-of-type(' + nth + ')';
        path.unshift(seg);
        el = el.parentElement;
      }
      return path.join(' > ');
    }
    function getReactSource(el) {
      var keys = Object.keys(el);
      for (var i = 0; i < keys.length; i++) {
        if (keys[i].startsWith('__reactFiber$') || keys[i].startsWith('__reactInternalInstance$')) {
          var fiber = el[keys[i]];
          while (fiber) {
            if (fiber._debugSource) {
              return {
                fileName: fiber._debugSource.fileName || null,
                lineNumber: fiber._debugSource.lineNumber || null,
                columnNumber: fiber._debugSource.columnNumber || null,
                componentName: (fiber.type && (typeof fiber.type === 'string' ? fiber.type : fiber.type.displayName || fiber.type.name)) || null
              };
            }
            if (fiber._debugOwner) { fiber = fiber._debugOwner; }
            else if (fiber.return) { fiber = fiber.return; }
            else break;
          }
        }
      }
      return null;
    }
    function getParentChain(el, depth) {
      var chain = [];
      var cur = el.parentElement;
      for (var i = 0; i < (depth || 5) && cur; i++) {
        var desc = cur.tagName.toLowerCase();
        if (cur.id) desc += '#' + cur.id;
        if (cur.className && typeof cur.className === 'string') { var cls = cur.className.trim().replace(/  +/g, ' ').split(' ').slice(0,2).join('.'); if (cls) desc += '.' + cls; }
        chain.push(desc);
        cur = cur.parentElement;
      }
      return chain;
    }
    function getChildSummary(el, max) {
      var kids = [];
      for (var i = 0; i < Math.min(el.children.length, max || 8); i++) {
        var c = el.children[i];
        var desc = c.tagName.toLowerCase();
        if (c.id) desc += '#' + c.id;
        kids.push(desc);
      }
      if (el.children.length > (max || 8)) kids.push('...(' + el.children.length + ' total)');
      return kids;
    }
    function getRelevantStyles(el) {
      var cs = window.getComputedStyle(el);
      var pick = ['display','position','width','height','color','background-color','font-size','font-family','padding','margin','border','flex','grid-template-columns','gap','overflow','opacity','z-index'];
      var out = {};
      pick.forEach(function(p) {
        var v = cs.getPropertyValue(p);
        if (v && v !== 'none' && v !== 'normal' && v !== 'auto' && v !== '0px' && v !== 'rgba(0, 0, 0, 0)') out[p] = v;
      });
      return out;
    }
    function onClick(e) {
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      var el = e.target;
      if (last) last.classList.remove('__paseo-hover');
      hoverLabel.style.display = 'none';
      var rect = el.getBoundingClientRect();
      var result = {
        tag: el.tagName.toLowerCase(),
        text: (el.innerText || '').substring(0, 500),
        selector: buildSelector(el),
        url: location.href,
        outerHTML: el.outerHTML.substring(0, 2000),
        computedStyles: Object.entries(getRelevantStyles(el)),
        boundingRect: { x: Math.round(rect.x), y: Math.round(rect.y), width: Math.round(rect.width), height: Math.round(rect.height) },
        scrolled: { x: window.scrollX, y: window.scrollY },
        reactSource: getReactSource(el),
        parentChain: getParentChain(el, 5),
        children: getChildSummary(el, 8)
      };
      destroy();
      answer({ state: 'chosen', element: result });
    }
    function onKey(e) {
      if (e.key === 'Escape') {
        cancel();
      }
    }
    function blockEvent(e) {
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
    }
    function destroy() {
      document.removeEventListener('mousemove', onMove, true);
      document.removeEventListener('click', onClick, true);
      document.removeEventListener('keydown', onKey, true);
      document.removeEventListener('mousedown', blockEvent, true);
      document.removeEventListener('mouseup', blockEvent, true);
      document.removeEventListener('auxclick', blockEvent, true);
      document.removeEventListener('pointerdown', blockEvent, true);
      document.removeEventListener('pointerup', blockEvent, true);
      document.removeEventListener('touchstart', blockEvent, true);
      document.removeEventListener('touchend', blockEvent, true);
      document.removeEventListener('focus', blockEvent, true);
      document.removeEventListener('submit', blockEvent, true);
      document.documentElement.classList.remove('__paseo-select-mode');
      if (last) last.classList.remove('__paseo-hover');
      if (hoverLabel.parentNode) hoverLabel.parentNode.removeChild(hoverLabel);
      style.remove();
      window.__paseoSelector = null;
    }
    function cancel() {
      destroy();
      answer({ state: 'cancelled' });
    }
    document.addEventListener('mousemove', onMove, true);
    document.addEventListener('click', onClick, true);
    document.addEventListener('keydown', onKey, true);
    document.addEventListener('mousedown', blockEvent, true);
    document.addEventListener('mouseup', blockEvent, true);
    document.addEventListener('auxclick', blockEvent, true);
    document.addEventListener('pointerdown', blockEvent, true);
    document.addEventListener('pointerup', blockEvent, true);
    document.addEventListener('touchstart', blockEvent, true);
    document.addEventListener('touchend', blockEvent, true);
    document.addEventListener('focus', blockEvent, true);
    document.addEventListener('submit', blockEvent, true);
    window.__paseoSelector = { destroy: cancel };
    return answered;
  }
})()
