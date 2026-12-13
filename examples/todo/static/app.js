// The page talks to the JSON API only; the server never builds HTML.
const list = document.getElementById("list");
const error = document.getElementById("error");

async function call(method, path, body) {
  const opts = { method, headers: {} };
  if (body !== undefined) {
    opts.headers["content-type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  const res = await fetch(path, opts);
  const data = res.status === 204 ? null : await res.json();
  error.textContent = res.ok ? "" : data.error;
  return res.ok ? data : null;
}

function row(todo) {
  const li = document.createElement("li");
  const box = document.createElement("input");
  box.type = "checkbox";
  box.checked = todo.done;
  box.onchange = async () => { await call("PATCH", `/api/todos/${todo.id}`, { done: box.checked }); load(); };
  const label = document.createElement("span");
  label.textContent = todo.title;
  if (todo.done) label.className = "done";
  const del = document.createElement("button");
  del.textContent = "Delete";
  del.onclick = async () => { await call("DELETE", `/api/todos/${todo.id}`); load(); };
  li.append(box, label, del);
  return li;
}

async function load() {
  const todos = await call("GET", "/api/todos");
  if (todos) list.replaceChildren(...todos.map(row));
}

document.getElementById("add").onsubmit = async (e) => {
  e.preventDefault();
  const input = document.getElementById("title");
  if (await call("POST", "/api/todos", { title: input.value })) input.value = "";
  load();
};

load();
