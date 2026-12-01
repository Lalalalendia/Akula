use super::*;

#[test]
fn account_preserves_unknown_subscription_and_validates_id(){
    let a=parse_account(br#"{"result":{"account":{"uid":123,"login":"fixture"},"plus":{"hasPlus":true}}}"#).unwrap();
    assert_eq!(a.id,"123");assert_eq!(a.has_plus,Some(true));
    let a=parse_account(br#"{"result":{"account":{"uid":"123"}}}"#).unwrap();
    assert_eq!(a.has_plus,None);
    assert_eq!(parse_account(br#"{"result":{"account":{"uid":"bad"}}}"#),Err(Error::InvalidResponse));
}

#[test]
fn configuration_and_http_denials(){
    assert!(Credentials::new("invalid client".into(),"fixture".into()).is_err());
    assert!(Credentials::new("fixture".into(),"".into()).is_err());
    assert!(Credentials::new("fixture".into(),"fixture".into()).is_ok());
    assert_eq!(transport::status(451),Error::AccessDenied);
    assert_eq!(transport::status(429),Error::RateLimited);
    assert_eq!(transport::status(302),Error::UnexpectedHttp(302));
}
