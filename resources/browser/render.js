JSON.stringify([...document.querySelectorAll('iframe.page')].map((frame) => {
  const doc = frame.contentDocument;
  const win = doc.defaultView;
  const slides = doc.querySelectorAll('section.slide');
  if (slides.length !== 1) return [{ kind: 'structure', detail: String(slides.length) }];
  const slide = slides[0];
  const box = slide.getBoundingClientRect();
  const toPx = 1920 / box.width;
  const minFont = box.width * 0.0125 - 0.01;
  const tolerance = 2;
  const svgNs = 'http://www.w3.org/2000/svg';
  const replaced = 'img, svg, video, canvas, iframe, object, embed';
  const findings = [];
  const flagged = new Set();
  const describe = (el) => {
    let s = el.localName;
    if (typeof el.className === 'string' && el.className.trim()) s += '.' + el.className.trim().split(/\s+/).join('.');
    const siblings = el.parentElement ? [...el.parentElement.children].filter(c => c.localName === el.localName) : [];
    if (siblings.length > 1) s += ':nth-of-type(' + (siblings.indexOf(el) + 1) + ')';
    return s;
  };
  const pathOf = (el) => {
    const parts = [];
    for (let e = el; e && e !== slide; e = e.parentElement) parts.unshift(describe(e));
    return ['section.slide', ...parts].join(' > ');
  };
  const textOf = (el) => (el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 40);
  const insideFlagged = (el) => {
    for (let e = el; e && e !== slide; e = e.parentElement) if (flagged.has(e)) return true;
    return false;
  };
  const ownText = (el) => [...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim());
  const hasContent = (el) => el.matches(replaced) || (el.textContent || '').trim() !== '' || el.querySelector(replaced) !== null;
  const beyond = (rect) => Object.entries({
    left: box.left - rect.left, right: rect.right - box.right, top: box.top - rect.top, bottom: rect.bottom - box.bottom,
  }).filter(([, v]) => v > tolerance).map(([k, v]) => k + ' ' + Math.round(v * toPx) + 'px');
  const clippedByAncestor = (el) => {
    for (let e = el; e && e !== slide; e = e.parentElement) {
      const s = win.getComputedStyle(e);
      if (s.overflowX !== 'visible' || s.overflowY !== 'visible') return true;
    }
    return false;
  };
  const exempt = (el) => el.closest('.notes, .bleed') !== null;
  const effectiveFontSize = (el, style) => {
    const size = parseFloat(style.fontSize);
    if (el.namespaceURI !== svgNs || el.localName === 'svg') return size;
    const m = el.getScreenCTM && el.getScreenCTM();
    return m ? size * Math.hypot(m.a, m.b) : size;
  };
  for (const el of [slide, ...slide.querySelectorAll('*')]) {
    if (el.closest('.notes')) continue;
    const style = win.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden') continue;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;
    const fontSize = effectiveFontSize(el, style);
    if (ownText(el) && fontSize < minFont) {
      findings.push({ kind: 'font-too-small', target: pathOf(el), detail: (fontSize / box.width * 100).toFixed(2) + 'cqw', text: textOf(el) });
    }
    if (el === slide || exempt(el) || insideFlagged(el)) continue;
    const inSvg = el.namespaceURI === svgNs && el.localName !== 'svg';
    const sides = inSvg || !hasContent(el) ? [] : beyond(rect);
    if (sides.length) {
      flagged.add(el);
      findings.push({ kind: 'overflow', target: pathOf(el), detail: sides.join(', '), text: textOf(el) });
      continue;
    }
    if (!inSvg && (style.overflowX !== 'visible' || style.overflowY !== 'visible')) {
      const dx = el.scrollWidth - el.clientWidth;
      const dy = el.scrollHeight - el.clientHeight;
      if (dx > tolerance || dy > tolerance) {
        flagged.add(el);
        const parts = [];
        if (dx > tolerance) parts.push('x ' + Math.round(dx * toPx) + 'px');
        if (dy > tolerance) parts.push('y ' + Math.round(dy * toPx) + 'px');
        findings.push({ kind: 'clipped', target: pathOf(el), detail: parts.join(', '), text: textOf(el) });
      }
    }
  }
  const walker = doc.createTreeWalker(slide, 4);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const el = node.parentElement;
    if (!node.textContent.trim() || !el || el.namespaceURI === svgNs) continue;
    if (exempt(el) || insideFlagged(el) || clippedByAncestor(el)) continue;
    const range = doc.createRange();
    range.selectNodeContents(node);
    const rect = range.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;
    const sides = beyond(rect);
    if (sides.length) {
      flagged.add(el);
      findings.push({ kind: 'overflow', target: pathOf(el), detail: sides.join(', '), text: textOf(el) });
    }
  }
  const inFlow = (el) => {
    const s = win.getComputedStyle(el);
    return s.display !== 'none' && s.visibility !== 'hidden' && !['absolute', 'fixed'].includes(s.position) && !exempt(el);
  };
  const extent = (root) => {
    const rects = [];
    const visit = (el) => {
      if (!inFlow(el)) return;
      const s = win.getComputedStyle(el);
      if (s.display !== 'contents') {
        const r = el.getBoundingClientRect();
        if (s.display !== 'inline' && r.width && r.height) rects.push(r);
      }
      if (el.matches(replaced) || (s.overflowX !== 'visible' && s.overflowY !== 'visible')) return;
      for (const child of el.children) visit(child);
    };
    visit(root);
    return rects.length && {
      left: Math.min(...rects.map(r => r.left)), right: Math.max(...rects.map(r => r.right)),
      top: Math.min(...rects.map(r => r.top)), bottom: Math.max(...rects.map(r => r.bottom)),
    };
  };
  const parts = [...slide.children].filter(el => hasContent(el) && !el.matches('style, script, template'))
    .map(el => ({ el, box: extent(el) })).filter(p => p.box);
  const depth = (a, b) => Math.min(
    Math.min(a.right, b.right) - Math.max(a.left, b.left),
    Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top),
  );
  parts.forEach((a, i) => parts.slice(i + 1).forEach((b) => {
    const placed = depth(a.el.getBoundingClientRect(), b.el.getBoundingClientRect()) > tolerance;
    const shared = depth(a.box, b.box);
    if (placed || shared <= tolerance) return;
    findings.push({ kind: 'overlap', target: pathOf(a.el), detail: describe(b.el) + ' by ' + Math.round(shared * toPx) + 'px', text: textOf(a.el) });
  }));
  for (const img of slide.querySelectorAll('img')) {
    const src = img.getAttribute('src') || '';
    if (!img.complete) findings.push({ kind: 'image-timeout', target: pathOf(img), detail: src });
    else if (img.naturalWidth === 0) findings.push({ kind: 'image-broken', target: pathOf(img), detail: src });
  }
  return findings;
}))
