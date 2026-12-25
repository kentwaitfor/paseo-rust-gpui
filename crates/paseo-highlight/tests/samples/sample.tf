# A comment
// Another
/* And
   one more */
terraform { required_version = ">= 1.0" }
variable "name" {
  type = map(object({ a = string, b = optional(number, 5) })), default = null
  description = "Say \"hi\" to ${var.user[0].name} and %{ if var.on ~}yes%{ else }no%{ endif ~} $${not} %%{not} $$${x} \n \u00e9 \U0001F600 \q"
}
resource "aws_instance" web {
  count = var.enabled ? length(var.list) : -1.5e3
  tags = merge(local.tags, { Name = "x-${count.index}", (var.key) = true, "quoted" : false })
  ids = [for k, v in var.map : upper(v) if v != "" && !startswith(v, "x")]
  all = { for s in list : s.id => s... }
  splat = aws_instance.web.*.id; full = var.list[*].id[0].0; sum = (1 + 2) * 3 % 4 / 5 >= 6 || a <= b
  user_data = <<-EOT
    #!/bin/bash
    echo ${var.name} "quotes" %{ for x in y }${x}%{ endfor }
    EOT not the end
  EOT
  other = <<EOF
Plain $ % text
EOF
  fn = provider::aws::arn_parse("a", b...)
  lifecycle { ignore_changes = [tags, é] }
  open = "open ${var.x
}
