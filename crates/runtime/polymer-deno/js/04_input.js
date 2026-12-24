import { op_input_get, op_input_keyboard_mouse } from "ext:core/ops";

class InputClient extends EventTarget {
  keyboardMouse = op_input_keyboard_mouse();

  get(index) {
    return op_input_get(index);
  }

  inputChanged(detail) {
    this.dispatchEvent(new CustomEvent("input", { detail: Object.freeze(detail) }));
  }
}

export function createInput() {
  const client = new InputClient();
  return Object.freeze({ polymerInput: client });
}
