// The toolbar page as the window puts it together from its parts.
import page from '../src-tauri/src/browser/controls/page.html?raw';
import style from '../src-tauri/src/browser/controls/style.css?raw';
import base from '../src-tauri/src/browser/controls/base.js?raw';
import tabs from '../src-tauri/src/browser/controls/tabs.js?raw';
import address from '../src-tauri/src/browser/controls/address.js?raw';
import menus from '../src-tauri/src/browser/controls/menus.js?raw';
import panels from '../src-tauri/src/browser/controls/panels.js?raw';
import questions from '../src-tauri/src/browser/controls/questions.js?raw';
import start from '../src-tauri/src/browser/controls/start.js?raw';
import main from '../src-tauri/src/browser/controls/main.js?raw';

const scripts = [base, tabs, address, menus, panels, questions, start, main].join('');

export default page.replace('<!--STYLE-->\n', () => style).replace('<!--SCRIPT-->\n', () => scripts);
