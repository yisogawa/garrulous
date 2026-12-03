(async () => {
  const within = (promise, ms) => Promise.race([promise, new Promise(r => setTimeout(r, ms))]);
  await Promise.all([...document.querySelectorAll('iframe.page')].map(async (f) => {
    const d = f.contentDocument;
    for (const i of d.images) i.loading = 'eager';
    await Promise.all([within(d.fonts.ready, 5000), ...[...d.images].map(i => i.complete ? 0 : within(new Promise(r => {
      i.addEventListener('load', r); i.addEventListener('error', r);
    }), 5000))]);
  }));
  return true;
})()
