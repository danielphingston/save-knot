// Starts the Rust interface and explains what to do if it cannot run.
import init, { start } from '/saveknot_ui.js';

const canvas = document.querySelector('#stage');
const notice = document.querySelector('#notice');
const text = document.querySelector('#notice-text');
const reload = document.querySelector('#reload');

function explain(message) {
  text.textContent = message;
  reload.hidden = false;
  notice.hidden = false;
}

reload.addEventListener('click', () => location.reload());
window.addEventListener('error', event => {
  if (event.error instanceof WebAssembly.RuntimeError) explain('The interface stopped unexpectedly. Backups are still running.');
});

try {
  await init({ module_or_path: '/saveknot_ui_bg.wasm' });
  await start(canvas);
  notice.hidden = true;
  canvas.focus();
} catch (error) {
  console.error(error);
  const supported = document.createElement('canvas').getContext('webgl2') || document.createElement('canvas').getContext('webgl');
  explain(supported
    ? 'The interface could not start. Backups are still running.'
    : 'This browser has WebGL turned off, which the interface needs. Turn on hardware acceleration or use another browser. Backups are still running.');
}
