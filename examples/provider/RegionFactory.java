package lab;

import org.keycloak.Config;
import org.keycloak.authorization.AuthorizationProvider;
import org.keycloak.authorization.model.Policy;
import org.keycloak.authorization.policy.evaluation.Evaluation;
import org.keycloak.authorization.policy.provider.PolicyProvider;
import org.keycloak.authorization.policy.provider.PolicyProviderFactory;
import org.keycloak.models.KeycloakSession;
import org.keycloak.models.KeycloakSessionFactory;
import org.keycloak.representations.idm.authorization.PolicyRepresentation;

/** Synthetic test provider. Only the explicit lab-region value "eu" grants access. */
public final class RegionFactory implements PolicyProviderFactory<PolicyRepresentation> {
    public String getId() { return "cloakspec-region"; }
    public String getName() { return "Synthetic region"; }
    public String getGroup() { return "Lab"; }
    public void init(Config.Scope config) {}
    public void postInit(KeycloakSessionFactory factory) {}
    public void close() {}
    public Class<PolicyRepresentation> getRepresentationType() { return PolicyRepresentation.class; }
    public PolicyRepresentation toRepresentation(Policy policy, AuthorizationProvider provider) {
        return new PolicyRepresentation();
    }
    public PolicyProvider create(KeycloakSession session) { return region(); }
    public PolicyProvider create(AuthorizationProvider provider) { return region(); }
    private PolicyProvider region() {
        return new PolicyProvider() {
            public void close() {}
            public void evaluate(Evaluation evaluation) {
                if (evaluation.getContext().getAttributes().containsValue("lab-region", "eu")) {
                    evaluation.grant();
                } else {
                    evaluation.deny();
                }
            }
        };
    }
}
