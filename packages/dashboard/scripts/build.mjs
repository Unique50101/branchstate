import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import { stripTypeScriptTypes } from 'node:module';
const root = new URL('../', import.meta.url);
const file = (name) => new URL(name, root);
await mkdir(file('dist/'), { recursive: true });
await Promise.all(['index.html', 'style.css'].map(name => copyFile(file('src/' + name), file('dist/' + name))));
const source = await readFile(file('src/app.ts'), 'utf8');
await writeFile(file('dist/app.js'), '// Generated via npm run build.\n' + stripTypeScriptTypes(source).replace(/^[ \t]+$/gm, ''));
