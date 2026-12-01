//! Refresh/resume share one OAuth exchange. Never persist an access token.
use super::{Client,Error,Session,secret_valid,tokens,rejected};
use zeroize::Zeroizing;

impl Session {
    /// Intended for the native secure store, not UI, settings or logs.
    pub fn with_refresh_token<R>(&self,store:impl FnOnce(&str,&str)->R)->Option<R>{
        self.refresh.as_ref().map(|token|store(&self.client_id,token.as_str()))
    }
}

impl Client {
    fn check_resume(&self,client_id:&str,refresh:&str)->Result<(),Error>{
        if client_id!=self.credentials.client_id{return Err(Error::WrongClient);}
        if !secret_valid(refresh){return Err(Error::InvalidConfiguration);}
        Ok(())
    }
    /// Restore only the grant saved for this integration's own client ID.
    /// No account is considered signed in before the server replies.
    pub fn resume(&self,client_id:&str,refresh:&str)->Result<Session,Error>{
        self.check_resume(client_id,refresh)?;
        self.exchange_refresh(refresh)
    }
    fn exchange_refresh(&self,refresh:&str)->Result<Session,Error>{
        let (code,body)=self.post_oauth("/token",&[
            ("grant_type","refresh_token"),("refresh_token",refresh),
            ("client_id",&self.credentials.client_id),
            ("client_secret",self.credentials.client_secret.as_str())])?;
        if code!=200{return Err(rejected(&body,code));}
        let mut next=tokens(&body,&self.credentials.client_id)?;
        if next.refresh.is_none(){next.refresh=Some(Zeroizing::new(refresh.to_owned()));}
        Ok(next)
    }
    pub fn refresh(&self,session:&mut Session)->Result<(),Error>{
        if session.client_id!=self.credentials.client_id{return Err(Error::WrongClient);}
        let refresh=session.refresh.as_ref().ok_or(Error::AccessExpired)?;
        let next=self.exchange_refresh(refresh.as_str())?;
        *session=next;Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::music_catalog::yandex::Credentials;
    #[test]
    fn resume_rejects_foreign_or_invalid_credentials_before_network(){
        let client=Client::new(Credentials::new("fixture".into(),"fixture-secret".into()).unwrap());
        assert!(matches!(client.resume("other","token"),Err(Error::WrongClient)));
        assert!(matches!(client.resume("fixture","bad\nvalue"),Err(Error::InvalidConfiguration)));
    }
    #[test]
    fn only_refresh_and_its_client_identity_are_exposed_to_store(){
        let session=tokens(br#"{"token_type":"bearer","access_token":"access","refresh_token":"refresh","expires_in":3600}"#,"fixture").unwrap();
        assert_eq!(session.with_refresh_token(|id,token|(id.to_owned(),token.to_owned())),Some(("fixture".into(),"refresh".into())));
        let ephemeral=tokens(br#"{"token_type":"bearer","access_token":"access","expires_in":3600}"#,"fixture").unwrap();
        assert!(ephemeral.with_refresh_token(|_,_|panic!("missing refresh token")).is_none());
    }
}
