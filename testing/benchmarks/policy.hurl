# Disposable lab only. All IDs come from this server.
POST {{base}}/realms/lab/protocol/openid-connect/token
[FormParams]
grant_type: client_credentials
client_id: sync
client_secret: {{sync}}
HTTP 200
[Asserts]
jsonpath "$.access_token" isString

POST {{base}}/realms/lab/protocol/openid-connect/token
[FormParams]
grant_type: client_credentials
client_id: inspector
client_secret: {{inspector}}
HTTP 200
[Captures]
token: jsonpath "$.access_token"

GET {{base}}/admin/realms/lab/clients?clientId=sync
Authorization: Bearer {{token}}
HTTP 200
[Captures]
caller: jsonpath "$[0].id"
[Asserts]
jsonpath "$" count == 1
jsonpath "$[0].clientId" == "sync"

GET {{base}}/admin/realms/lab/clients/{{caller}}/service-account-user
Authorization: Bearer {{token}}
HTTP 200
[Captures]
subject: jsonpath "$.id"
[Asserts]
jsonpath "$.enabled" == true

GET {{base}}/admin/realms/lab/clients?clientId=directory-api
Authorization: Bearer {{token}}
HTTP 200
[Captures]
api: jsonpath "$[0].id"
[Asserts]
jsonpath "$" count == 1
jsonpath "$[0].clientId" == "directory-api"

GET {{base}}/admin/realms/lab/clients/{{api}}/authz/resource-server/resource?name=users&exactName=true&max=2
Authorization: Bearer {{token}}
HTTP 200
[Captures]
resource: jsonpath "$[0]._id"
[Asserts]
jsonpath "$" count == 1
jsonpath "$[0].name" == "users"

POST {{base}}/admin/realms/lab/clients/{{api}}/authz/resource-server/policy/evaluate
Authorization: Bearer {{token}}
Content-Type: application/json
{"clientId":"{{caller}}","userId":"{{subject}}","context":{"attributes":{}},"resources":[{"_id":"{{resource}}","scopes":[{"name":"read"}]}]}
HTTP 200
[Asserts]
jsonpath "$.results" count == 1
jsonpath "$.results[0].resource._id" == "{{resource}}"
jsonpath "$.results[0].scopes[0].name" == "read"
jsonpath "$.results[0].status" == "PERMIT"
jsonpath "$.status" == "PERMIT"

POST {{base}}/admin/realms/lab/clients/{{api}}/authz/resource-server/policy/evaluate
Authorization: Bearer {{token}}
Content-Type: application/json
{"clientId":"{{caller}}","userId":"{{subject}}","context":{"attributes":{}},"resources":[{"_id":"{{resource}}","scopes":[{"name":"delete"}]}]}
HTTP 200
[Asserts]
jsonpath "$.results" count == 1
jsonpath "$.results[0].resource._id" == "{{resource}}"
jsonpath "$.results[0].scopes[0].name" == "delete"
jsonpath "$.results[0].status" == "{{delete}}"
jsonpath "$.status" == "{{delete}}"
