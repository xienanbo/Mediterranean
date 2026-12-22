export interface HostAuth {
  type: "password" | "private_key" | "none";
  secret_ref?: string;
  path?: string;
  passphrase_ref?: string | null;
}

export interface Host {
  id: string;
  name: string;
  address: string;
  port: number;
  username: string;
  auth?: HostAuth;
  tags: string[];
  managed_by?: string | null;
  cloud_account_id?: string | null;
  cloud_provider?: string | null;
  cloud_instance_id?: string | null;
}
