# Synthetic local state only. The built-in resource needs no provider credentials.
terraform {
  required_version = ">= 1.5"
}

variable "realm_file" {
  type = string
}

resource "terraform_data" "cloakspec" {
  input = jsondecode(file(var.realm_file))
}
