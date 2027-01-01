variable "project_name" {
  description = "Prefix applied to AWS resources."
  type        = string
  default     = "modern-lms"
}

variable "aws_region" {
  description = "AWS region to deploy into."
  type        = string
  default     = "us-east-1"
}

variable "vpc_cidr" {
  description = "CIDR block for the VPC."
  type        = string
  default     = "10.42.0.0/16"
}

variable "eks_cluster_version" {
  description = "Kubernetes version for EKS."
  type        = string
  default     = "1.31"
}

variable "db_instance_class" {
  description = "RDS PostgreSQL instance class."
  type        = string
  default     = "db.t4g.medium"
}

variable "db_username" {
  description = "Master username for RDS PostgreSQL."
  type        = string
  default     = "mlms_admin"
}

variable "db_password" {
  description = "Master password for RDS PostgreSQL."
  type        = string
  sensitive   = true
}
