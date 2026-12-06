import { op_credentials_list, op_credentials_login, op_credentials_logout } from "ext:core/ops";

export function createCredentials() {
  const Credentials = new EventTarget();
  Object.defineProperties(Credentials, {
    list: { value: () => Object.freeze(op_credentials_list().map(item => Object.freeze(item))) },
    login: { value: id => op_credentials_login(String(id)) },
    logout: { value: id => op_credentials_logout(String(id)) },
  });
  return Object.freeze({
    Credentials,
    changed() {
      Credentials.dispatchEvent(new Event("change"));
    },
  });
}
