(() => {
  if (location.origin !== 'https://www.figma.com' && location.origin !== 'https://figma.com') return;
  const gl = document.createElement('canvas').getContext('webgl2');
  const features = [!!window.WebAssembly, !!gl, !!navigator.gpu];
  gl?.getExtension('WEBGL_lose_context')?.loseContext();
  function sample() {
    const bits = [
      ...features,
      /^\/(login|signup)(\/|$)/.test(location.pathname) || !!document.querySelector('input[type=password]'),
      [...document.querySelectorAll('canvas')].some(c => c.clientWidth > 300 && c.clientHeight > 200),
      /^\/(design|file|board|slides)\//.test(location.pathname)
    ].map(Number).join('');
    const previous = document.title;
    const marker = 'canvas-probe-' + bits;
    document.title = marker;
    setTimeout(() => { if (document.title === marker) document.title = previous; }, 250);
  }
  [1000, 5000, 15000].forEach(delay => setTimeout(sample, delay));
})();
