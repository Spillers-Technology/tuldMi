#!/usr/bin/env bash
# Run with Bash in Azure Cloud Shell after protecting GitHub's release environment.
# Creates one dedicated identity. No GitHub login, client secret or token export.
set -euo pipefail

fail() { echo "$1" >&2; exit 1; }
azure() { az "$@" --only-show-errors --output json; }
guid() {
  jq -er "$1 | strings | select(test(\"^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$\"))"
}

[[ $# == 0 ]] || fail 'This script takes no arguments.'
readonly name=tuldmi-release-signing
# GitHub GET /repos/Spillers-Technology/tuldMi/actions/oidc/customization/sub
readonly subject='repo:Spillers-Technology@72566642/tuldMi@1430510528:environment:release'
readonly role='2837e146-70d7-4cfd-ad55-7efa6464f958'
readonly api='2024-09-30-preview'
readonly graph='https://graph.microsoft.com/v1.0'

context=$(azure account show)
jq -e '.environmentName == "AzureCloud" and .state == "Enabled"' <<<"$context" >/dev/null ||
  fail 'Select the Azure public cloud subscription containing the signing account.'
subscription=$(guid .id <<<"$context")
tenant=$(guid .tenantId <<<"$context")
account="/subscriptions/$subscription/resourceGroups/RG0/providers/Microsoft.CodeSigning/codeSigningAccounts/jdspille"
profile="$account/certificateProfiles/primary-profile"

echo 'Checking Azure account, certificate profile and signer role.' >&2
azure rest --method get --url "https://management.azure.com$account?api-version=$api" |
  jq -e '.properties.accountUri | rtrimstr("/") == "https://eus.codesigning.azure.net"' >/dev/null ||
  fail 'Select the subscription containing the East US jdspille signing account.'
azure rest --method get --url "https://management.azure.com$profile?api-version=$api" |
  jq -e '.properties.status == "Active" and .properties.profileType == "PublicTrust"' >/dev/null ||
  fail 'The primary-profile certificate profile must be active and public trust.'
azure role definition list --name "$role" --scope "$profile" |
  jq -e --arg role "$role" 'length == 1 and .[0].name == $role and
    .[0].roleName == "Artifact Signing Certificate Profile Signer"' >/dev/null ||
  fail 'Could not verify the Artifact Signing Certificate Profile Signer role.'

# A display name is not unique in Entra. Mark the app at creation and refuse
# unrelated registrations, additional credentials or other owners on a rerun.
echo 'Checking the dedicated tuldMi app and service principal.' >&2
operator=$(azure ad signed-in-user show | guid .id)
apps=$(azure ad app list --filter "displayName eq '$name'")
case $(jq -er 'arrays | length' <<<"$apps") in
  0)
    body=$(jq -nc --arg name "$name" --arg subject "$subject" \
      '{displayName:$name,signInAudience:"AzureADMyOrg",notes:$subject}')
    app=$(azure rest --method post --url "$graph/applications" --body "$body")
    ;;
  1) app=$(jq '.[0]' <<<"$apps") ;;
  *) fail 'Multiple matching app registrations. Inspect Entra before retrying.' ;;
esac
app_id=$(guid .id <<<"$app")
client=$(guid .appId <<<"$app")
jq -e --arg name "$name" --arg subject "$subject" '
  .displayName == $name and .signInAudience == "AzureADMyOrg" and .notes == $subject
  and .passwordCredentials == [] and .keyCredentials == []' <<<"$app" >/dev/null ||
  fail 'Refusing to adopt an app without the expected marker and credential policy.'
check_owners() {
  azure ad "$1" owner list --id "$client" |
    jq -e --arg operator "$operator" 'arrays | all(.id == $operator)' >/dev/null ||
    fail 'Only the provisioning operator may own this dedicated identity.'
}
check_owners app

principals=$(azure ad sp list --filter "appId eq '$client'")
case $(jq -er 'arrays | length' <<<"$principals") in
  0) sp=$(azure ad sp create --id "$client") ;;
  1) sp=$(jq '.[0]' <<<"$principals") ;;
  *) fail 'Unexpected service principal list.' ;;
esac
principal=$(guid .id <<<"$sp")
jq -e --arg client "$client" '
  .appId == $client and .accountEnabled == true and .servicePrincipalType == "Application"
  and .passwordCredentials == [] and .keyCredentials == []' <<<"$sp" >/dev/null ||
  fail 'Unexpected service principal or credentials.'
check_owners sp

assignments=$(azure role assignment list --all --assignee-object-id "$principal" --fill-principal-name false)
jq -e --arg profile "$profile" --arg role "$role" --arg principal "$principal" '
  arrays | length <= 1 and all(.principalId == $principal and
    (.scope | ascii_downcase) == ($profile | ascii_downcase) and
    (.roleDefinitionId | endswith("/" + $role)) and .condition == null)' <<<"$assignments" >/dev/null ||
  fail 'Unexpected Azure role assignments on this identity. Review before granting trust.'

echo 'Checking GitHub federation and certificate profile access.' >&2
credential=$(jq -nc --arg subject "$subject" '{
  name:"github-release", issuer:"https://token.actions.githubusercontent.com",
  subject:$subject, audiences:["api://AzureADTokenExchange"]}')
credentials=$(azure ad app federated-credential list --id "$app_id")
if jq -e '. == []' <<<"$credentials" >/dev/null; then
  azure ad app federated-credential create --id "$app_id" --parameters "$credential" >/dev/null
  credentials=$(azure ad app federated-credential list --id "$app_id")
fi
jq -e --argjson expected "$credential" '
  arrays | map({name,issuer,subject,audiences}) == [$expected]' <<<"$credentials" >/dev/null ||
  fail 'Federated credentials must trust only the tuldMi release environment.'

if jq -e '. == []' <<<"$assignments" >/dev/null; then
  azure role assignment create --assignee-object-id "$principal" --assignee-principal-type ServicePrincipal \
    --role "$role" --scope "$profile" >/dev/null
fi
printf 'AZURE_CLIENT_ID=%s\nAZURE_TENANT_ID=%s\nAZURE_SUBSCRIPTION_ID=%s\n' "$client" "$tenant" "$subscription"
