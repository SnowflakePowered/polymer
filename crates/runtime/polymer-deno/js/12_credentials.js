import { op_credentials_list, op_credentials_login, op_credentials_logout, op_credentials_user_info } from "ext:core/ops";

export function createCredentials() {
  const Credentials = new EventTarget();
  Object.defineProperties(Credentials, {
    list: { value: () => Object.freeze(op_credentials_list().map(item => Object.freeze(item))) },
    login: { value: id => op_credentials_login(String(id)) },
    logout: { value: id => op_credentials_logout(String(id)) },
    userInfo: { value: async id => { const info = await op_credentials_user_info(String(id)); return info && Object.freeze(info); } },
  });
  return Object.freeze({
    Credentials,
    changed() {
      Credentials.dispatchEvent(new Event("change"));
    },
  });
}
