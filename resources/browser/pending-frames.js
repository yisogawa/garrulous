JSON.stringify([...document.querySelectorAll('iframe.page')].flatMap((f, i) => {
  const d = f.contentDocument;
  return d && d.location.href !== 'about:blank' && d.readyState !== 'loading' ? [] : [i];
}))
