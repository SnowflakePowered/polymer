import { useLocation } from "@solidjs/router";
import { useShell } from "../app/shell-context";
import { useInputScope } from "../ui/input";
/** Screen fallback; overlays and controls register more specific scopes. */
export function InputNavigation() {
  const shell = useShell();
  const location = useLocation();
  useInputScope(() => ({ root: document.body, enabled: !shell.model.launch, navigation: true, handle: action => {
    if (action.type !== "back") return false;
    if (location.pathname === "/") { shell.navigate("/home"); return true; }
    if (/^\/(saves|storage|controllers|accounts|settings)$/.test(location.pathname)) { shell.leavePage(); return true; }
    return false;
  } }));
  return null;
}
