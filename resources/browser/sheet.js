(labels) => {
  const columns = 3, perSheet = 12, width = 640, height = 360, gap = 16, caption = 32;
  const column = width + gap, row = height + caption + gap;
  const frames = [...document.querySelectorAll('iframe.page')];
  const sheets = [];
  let top = 0;
  document.body.style.cssText = 'position: relative; background: #888';
  for (let start = 0; start < frames.length; start += perSheet) {
    const group = frames.slice(start, start + perSheet);
    const rows = Math.ceil(group.length / columns);
    group.forEach((frame, i) => {
      const x = gap + (i % columns) * column, y = top + gap + Math.floor(i / columns) * row;
      frame.style.cssText = `position: absolute; left: 0; top: 0; transform-origin: 0 0; transform: translate(${x}px, ${y}px) scale(${width / frame.offsetWidth})`;
      const label = document.createElement('div');
      label.textContent = labels[start + i];
      label.style.cssText = `position: absolute; left: ${x}px; top: ${y + height}px; width: ${width}px; font: 20px/${caption}px sans-serif; color: #fff; white-space: nowrap; overflow: hidden`;
      document.body.append(label);
    });
    const size = rows * row + gap;
    sheets.push([top, Math.min(columns, frames.length) * column + gap, size]);
    top += size;
  }
  document.documentElement.style.background = '#888';
  document.body.style.height = top + 'px';
  return JSON.stringify(sheets);
}
