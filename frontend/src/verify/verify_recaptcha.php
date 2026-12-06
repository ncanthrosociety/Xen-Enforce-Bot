<?php
	define('USE_DATABASE',1);
	include 'databank.php';
	include 'common.php';

	if (!recaptcha_configured()) {
		go_to('index.php', request_text($_POST, 'actid'), '');
	}

	// The override exists for the tests; unset means reCAPTCHA.
	handle_submission($DB_OBJ, 'index_recaptcha.php', 'g-recaptcha-response',
		getenv("XEN_RECAPTCHA_VERIFY_URL") ?: "https://www.google.com/recaptcha/api/siteverify",
		array('secret' => (string)getenv("XEN_RECAPTCHA_SECRET")));
?>
