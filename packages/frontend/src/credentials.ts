import type { CredentialsApi, CredentialSummary } from "./polymer";
import { errorMessage } from "./format";

export class CredentialsController extends EventTarget {
  accounts: readonly CredentialSummary[];
  busy: string | null = null;
  private disposed = false;

  constructor(private readonly api: CredentialsApi = window.Polymer.credentials) {
    super();
    this.accounts = api.list();
  }

  start() {
    this.api.addEventListener("change", this.onChange);
    this.onChange();
  }

  dispose() {
    this.disposed = true;
    this.api.removeEventListener("change", this.onChange);
  }

  login(id: string): Promise<void> {
    return this.run(id, () => this.api.login(id));
  }

  logout(id: string): Promise<void> {
    return this.run(id, () => this.api.logout(id));
  }

  private async run(id: string, work: () => Promise<void>) {
    this.busy = id;
    this.changed();
    try {
      await work();
    } catch (error) {
      if (!this.disposed && !errorMessage(error).includes("closed before logging in")) {
        this.dispatchEvent(new CustomEvent("error", { detail: error }));
      }
    } finally {
      this.busy = null;
      if (!this.disposed) {
        this.accounts = this.api.list();
        this.changed();
      }
    }
  }

  private readonly onChange = () => {
    this.accounts = this.api.list();
    this.changed();
  };

  private changed() {
    this.dispatchEvent(new Event("change"));
  }
}
